mod install;
mod rule;

pub use install::Binary;
pub use rule::record_json;

use mergelint_model::Sha;
use mergelint_ports::{Checkout, LocalError, PassCache, Ran, Runner, Turn, Unreplayed};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    folder: PathBuf,
}

impl Local {
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
        }
    }

    fn git(&self, arguments: &[&str], index: Option<&Path>) -> Result<String, LocalError> {
        self.git_said(arguments, index)
            .map(|said| String::from_utf8_lossy(&said).trim().to_owned())
    }

    fn git_said(&self, arguments: &[&str], index: Option<&Path>) -> Result<Vec<u8>, LocalError> {
        let asked = arguments.join(" ");
        let mut command = Command::new("git");
        command.args(arguments).current_dir(&self.folder);
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        let output = command
            .output()
            .map_err(|error| LocalError(format!("git did not start: {error}")))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(LocalError(format!(
                "git {asked} failed in {}: {}",
                self.folder.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }

    fn paths_since_the_default_branch(&self) -> Option<Vec<String>> {
        let left = self
            .git(&["merge-base", "HEAD", "refs/remotes/origin/HEAD"], None)
            .ok()?;
        let commits = self
            .git_said(&["rev-list", &format!("{left}..HEAD")], None)
            .ok()?;
        let committed = self
            .git_fed(
                &[
                    "diff-tree",
                    "--stdin",
                    "--no-commit-id",
                    "-r",
                    "-m",
                    "--name-only",
                    "--no-renames",
                    "--ignore-submodules=none",
                    "-z",
                ],
                &commits,
            )
            .ok()?;
        let uncommitted = self
            .git_said(
                &[
                    "diff-index",
                    "--name-only",
                    "--no-renames",
                    "--ignore-submodules=none",
                    "-z",
                    "HEAD",
                ],
                None,
            )
            .ok()?;
        let untracked = self
            .git_said(
                &[
                    "ls-files",
                    "-z",
                    "--others",
                    "--exclude-standard",
                    "--full-name",
                    "--",
                    ":/",
                ],
                None,
            )
            .ok()?;
        let mut paths: Vec<String> = committed
            .split(|byte| *byte == 0)
            .chain(uncommitted.split(|byte| *byte == 0))
            .chain(untracked.split(|byte| *byte == 0))
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect();
        paths.sort();
        paths.dedup();
        Some(paths)
    }

    fn git_fed(&self, arguments: &[&str], input: &[u8]) -> Result<Vec<u8>, LocalError> {
        let asked = arguments.join(" ");
        let mut child = Command::new("git")
            .args(arguments)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| LocalError(format!("git did not start: {error}")))?;
        let feeding = child.stdin.take().map(|mut stdin| {
            let input = input.to_vec();
            std::thread::spawn(move || stdin.write_all(&input))
        });
        let output = child
            .wait_with_output()
            .map_err(|error| LocalError(format!("git {asked} did not finish: {error}")))?;
        if let Some(feeding) = feeding {
            feeding
                .join()
                .map_err(|_| LocalError(format!("git {asked} could not be fed")))?
                .map_err(|error| LocalError(format!("git {asked} could not be fed: {error}")))?;
        }
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(LocalError(format!(
                "git {asked} failed in {}: {}",
                self.folder.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }

    fn index_copied_to(&self, copy: &Path) -> std::io::Result<()> {
        let index = self.folder.join(
            self.git(&["rev-parse", "--git-path", "index"], None)
                .map_err(|error| std::io::Error::other(error.0))?,
        );
        if !index.exists() {
            return Ok(());
        }
        fs::copy(&index, copy)?;
        File::options()
            .write(true)
            .open(copy)?
            .set_modified(fs::metadata(&index)?.modified()?)
    }

    fn overlooked(&self) -> Result<Overlooked, LocalError> {
        let top = self.git(&["rev-parse", "--show-toplevel"], None)?;
        let listed = self.git_said(&["-C", &top, "ls-files", "-v", "-z"], None)?;
        let there = listed
            .split(|byte| *byte == 0)
            .filter_map(|entry| Some((*entry.first()?, entry.get(2..)?)))
            .filter(|(mark, path)| {
                let left_out = mark.eq_ignore_ascii_case(&b's');
                let named = Path::new(&top).join(String::from_utf8_lossy(path).as_ref());
                (left_out || mark.is_ascii_lowercase())
                    && !(left_out && fs::symlink_metadata(named).is_err())
            })
            .map(|(_, path)| path.to_vec())
            .collect();
        Ok(Overlooked { top, there })
    }

    fn scratch(&self) -> Result<Scratch, LocalError> {
        let kept = self.kept()?;
        let all = kept.join("scratch");
        let failed = |at: &Path, error: std::io::Error| {
            LocalError(format!("{} could not be written: {error}", at.display()))
        };
        fs::create_dir_all(&all).map_err(|error| failed(&all, error))?;
        for left in fs::read_dir(&all).into_iter().flatten().flatten() {
            let abandoned =
                File::open(left.path().join(HELD)).is_ok_and(|held| held.try_lock().is_ok());
            if abandoned {
                let _ = fs::remove_dir_all(left.path());
            }
        }
        let name = format!(
            "{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        );
        let making = kept.join(format!("making-{name}"));
        fs::create_dir(&making).map_err(|error| failed(&making, error))?;
        let held = File::create(making.join(HELD))
            .and_then(|held| held.lock().map(|()| held))
            .map_err(|error| failed(&making, error));
        let folder = all.join(name);
        let made = held.and_then(|held| {
            fs::rename(&making, &folder)
                .map(|()| Scratch {
                    folder: folder.clone(),
                    held: Some(held),
                })
                .map_err(|error| failed(&folder, error))
        });
        if made.is_err() {
            let _ = fs::remove_dir_all(&making);
        }
        made
    }

    fn index_that_overlooks_nothing(
        &self,
        overlooked: &Overlooked,
    ) -> Result<(Scratch, PathBuf), LocalError> {
        let scratch = self.scratch()?;
        let index = scratch.folder.join("index");
        self.index_copied_to(&index).map_err(|error| {
            LocalError(format!("{} could not be written: {error}", index.display()))
        })?;
        if !overlooked.there.is_empty() {
            self.forgotten_in(&index, overlooked)?;
        }
        Ok((scratch, index))
    }

    fn forgotten_in(&self, index: &Path, overlooked: &Overlooked) -> Result<(), LocalError> {
        let top = &overlooked.top;
        let entries = self.git_said(&["-C", top, "ls-files", "--stage", "-z"], Some(index))?;
        let mut entered = Command::new("git")
            .args(["-C", top])
            .args(NOTHING_ASSUMED)
            .args(["update-index", "-z", "--index-info"])
            .env("GIT_INDEX_FILE", index)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| LocalError(format!("git did not start: {error}")))?;
        if let Some(mut again) = entered.stdin.take() {
            for entry in entries.split(|byte| *byte == 0) {
                let path = entry
                    .iter()
                    .position(|byte| *byte == b'\t')
                    .and_then(|tab| entry.get(tab + 1..));
                if path.is_some_and(|path| overlooked.there.contains(path)) {
                    let _ = again.write_all(entry);
                    let _ = again.write_all(b"\0");
                }
            }
        }
        let entered = entered
            .wait()
            .map_err(|error| LocalError(format!("git did not finish: {error}")))?;
        if entered.success() {
            Ok(())
        } else {
            Err(LocalError(format!(
                "git could not look at the files marked to be overlooked in {top}"
            )))
        }
    }

    fn changed_out_of_sight(&self) -> Result<bool, LocalError> {
        let overlooked = self.overlooked()?;
        if overlooked.there.is_empty() {
            return Ok(false);
        }
        let (_scratch, index) = self.index_that_overlooks_nothing(&overlooked)?;
        let mut asked = vec!["-C", &overlooked.top, "--no-optional-locks"];
        asked.extend(NOTHING_ASSUMED);
        asked.extend(["status", "--porcelain", "-z"]);
        asked.extend(["--untracked-files=no", "--ignore-submodules=none"]);
        Ok(!self.git_said(&asked, Some(&index))?.is_empty())
    }

    pub fn origin(&self) -> Option<String> {
        self.git(&["remote", "get-url", "origin"], None).ok()
    }

    pub fn git_version(&self) -> Result<(u32, u32), LocalError> {
        let said = self.git(&["--version"], None)?;
        let mut numbers = said
            .split_whitespace()
            .find(|word| word.starts_with(|first: char| first.is_ascii_digit()))
            .unwrap_or_default()
            .split('.')
            .map(|part| part.parse::<u32>().ok());
        match (numbers.next().flatten(), numbers.next().flatten()) {
            (Some(major), Some(minor)) => Ok((major, minor)),
            _ => Err(LocalError(format!("git said its version as \"{said}\""))),
        }
    }

    pub fn on_the_default_branch(&self, path: &str) -> Result<Option<String>, LocalError> {
        let below_the_top = self.git(&["rev-parse", "--show-prefix"], None)?;
        if !below_the_top.is_empty() {
            return Err(LocalError(format!(
                "this directory is {below_the_top} inside the checkout, not its top"
            )));
        }
        if !self.knows_the_default_branch() {
            return Err(LocalError("refs/remotes/origin/HEAD is not set".to_owned()));
        }
        let spec = format!("refs/remotes/origin/HEAD:{path}");
        if self.git_said(&["cat-file", "-e", &spec], None).is_err() {
            return Ok(None);
        }
        self.git_said(&["cat-file", "blob", &spec], None)
            .map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub fn knows_the_default_branch(&self) -> bool {
        self.git(
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                "refs/remotes/origin/HEAD",
            ],
            None,
        )
        .is_ok()
    }

    pub fn finds(&self, program: &str) -> bool {
        Command::new("sh")
            .args(["-c", "command -v \"$1\" >/dev/null", "sh", program])
            .current_dir(&self.folder)
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn kept(&self) -> Result<PathBuf, LocalError> {
        let common = self.git(&["rev-parse", "--git-common-dir"], None)?;
        fs::canonicalize(self.folder.join(&common))
            .map(|common| common.join("mergelint"))
            .map_err(|error| {
                LocalError(format!(
                    "git's directory {common} could not be found: {error}"
                ))
            })
    }

    fn entry(&self, tree: &str, name: &str) -> Option<PathBuf> {
        let plain = |text: &str| {
            !text.is_empty()
                && text
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        };
        (plain(tree) && plain(name))
            .then(|| self.kept().ok())
            .flatten()
            .map(|kept| kept.join("passed").join(tree).join(name))
    }
}

impl Checkout for Local {
    fn touched(&self) -> Result<Option<Vec<String>>, LocalError> {
        Ok(self.paths_since_the_default_branch())
    }

    fn head(&self) -> Result<Sha, LocalError> {
        let printed = self.git(&["rev-parse", "HEAD"], None)?;
        Sha::parse(&printed).map_err(|invalid| LocalError(format!("git's head is {invalid}")))
    }

    fn clean(&self) -> Result<bool, LocalError> {
        let changed = self.git(
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ],
            None,
        )?;
        Ok(changed.is_empty() && !self.changed_out_of_sight()?)
    }

    fn tree(&self) -> Result<String, LocalError> {
        let overlooked = self.overlooked()?;
        let (_scratch, index) = self.index_that_overlooks_nothing(&overlooked)?;
        let mut asked = vec!["-C", &overlooked.top];
        asked.extend(NOTHING_ASSUMED);
        asked.extend(["add", "--all", "--sparse"]);
        self.git(&asked, Some(&index)).map_err(|error| {
            LocalError(format!(
                "git could not work out the tree of these files, which needs git 2.34 or newer: {}",
                error.0
            ))
        })?;
        self.git(&["write-tree"], Some(&index))
    }

    fn tree_under(&self, tree: &str, keep: &dyn Fn(&str) -> bool) -> Result<String, LocalError> {
        let listed = self.git_said(
            &[
                "--no-replace-objects",
                "ls-tree",
                "-r",
                "-z",
                "--full-tree",
                tree,
            ],
            None,
        )?;
        let mut kept = Vec::new();
        for entry in listed.split(|byte| *byte == 0) {
            let Some(at) = entry.iter().position(|byte| *byte == b'\t') else {
                continue;
            };
            if keep(&String::from_utf8_lossy(&entry[at + 1..])) {
                kept.extend_from_slice(entry);
                kept.push(0);
            }
        }
        let key = self.git_fed(&["hash-object", "--stdin"], &kept)?;
        Ok(String::from_utf8_lossy(&key).trim().to_owned())
    }

    fn tree_at(&self, commit: &Sha) -> Result<String, LocalError> {
        self.git(
            &[
                "--no-replace-objects",
                "rev-parse",
                "--verify",
                &format!("{commit}^{{tree}}"),
            ],
            None,
        )
    }

    fn replayed(&self, base_then: &Sha, head_then: &Sha, onto: &Sha) -> Result<String, Unreplayed> {
        let scratch = self
            .scratch()
            .map_err(|error| Unreplayed::Failed(error.0))?;
        let common = self
            .git(&["rev-parse", "--git-common-dir"], None)
            .map_err(|error| Unreplayed::Failed(error.0))?;
        let objects =
            fs::canonicalize(self.folder.join(common).join("objects")).map_err(|error| {
                Unreplayed::Failed(format!("git's objects could not be found: {error}"))
            })?;
        let apart =
            Apart::over(&objects, &scratch.folder.join("apart"), onto).ok_or_else(|| {
                Unreplayed::Failed(
                    "a git directory of its own could not be made to replay it in".to_owned(),
                )
            })?;
        for commit in [base_then, head_then, onto] {
            if !apart.has(commit) {
                return Err(Unreplayed::Missing(commit.clone()));
            }
        }
        apart.merged(base_then, head_then, onto)
    }
}

#[derive(Debug)]
struct Apart {
    git_dir: String,
    no_attributes: String,
}

impl Apart {
    fn git(&self) -> Command {
        let mut git = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                git.env_remove(name);
            }
        }
        git.env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        if !self.git_dir.is_empty() {
            git.args(["--git-dir", &self.git_dir]);
        }
        git
    }

    fn printed(mut git: Command) -> Option<String> {
        let output = git.output().ok().filter(|output| output.status.success())?;
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .filter(|line| Sha::parse(line).is_ok())
            .map(str::to_owned)
    }

    fn over(objects: &Path, apart: &Path, like: &Sha) -> Option<Self> {
        let format = if like.as_str().len() == 64 {
            "sha256"
        } else {
            "sha1"
        };
        let mut made = Self {
            git_dir: String::new(),
            no_attributes: String::new(),
        };
        let started = made
            .git()
            .args(["init", "--quiet", "--bare"])
            .arg(format!("--object-format={format}"))
            .arg(apart)
            .status()
            .ok()?;
        if !started.success() {
            return None;
        }
        fs::write(
            apart.join("objects").join("info").join("alternates"),
            format!("{}\n", objects.display()),
        )
        .ok()?;
        made.git_dir = apart.to_str()?.to_owned();
        let mut empty_tree = made.git();
        empty_tree.args(["hash-object", "-t", "tree", "-w", "--stdin"]);
        made.no_attributes = Self::printed(empty_tree)?;
        Some(made)
    }

    fn has(&self, commit: &Sha) -> bool {
        let mut there = self.git();
        there.args(["cat-file", "-e", &format!("{commit}^{{commit}}")]);
        there.status().is_ok_and(|status| status.success())
    }

    fn merged(&self, base_then: &Sha, head_then: &Sha, onto: &Sha) -> Result<String, Unreplayed> {
        let mut merge = self.git();
        merge
            .arg(format!("--attr-source={}", self.no_attributes))
            .args([
                "-c",
                "core.attributesFile=/dev/null",
                "-c",
                "merge.default=text",
                "-c",
                "merge.renormalize=false",
                "-c",
                "merge.renames=false",
                "-c",
                "merge.directoryRenames=false",
                "merge-tree",
                "--write-tree",
            ])
            .arg(format!("--merge-base={base_then}"))
            .args([onto.as_str(), head_then.as_str()])
            .stderr(Stdio::piped());
        let output = merge
            .output()
            .map_err(|error| Unreplayed::Failed(format!("git did not start: {error}")))?;
        let tree = String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .filter(|line| Sha::parse(line).is_ok())
            .map(str::to_owned);
        match (output.status.code(), tree) {
            (Some(0), Some(tree)) => Ok(tree),
            (Some(1), _) => Err(Unreplayed::Conflicts),
            _ => Err(Unreplayed::Failed(format!(
                "git could not replay it: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))),
        }
    }
}

impl Runner for Local {
    fn run(&self, command: &str) -> Result<Ran, LocalError> {
        let started = std::time::Instant::now();
        let output = Command::new("sh")
            .arg("-c")
            .arg(format!("exec 2>&1\n{command}"))
            .current_dir(&self.folder)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| LocalError(format!("sh did not start for \"{command}\": {error}")))?;
        Ok(Ran {
            passed: output.status.success(),
            output: String::from_utf8_lossy(&output.stdout).into_owned(),
            took: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }
}

const NOTHING_ASSUMED: [&str; 2] = ["-c", "core.ignoreStat=false"];

#[derive(Debug)]
struct Overlooked {
    top: String,
    there: HashSet<Vec<u8>>,
}

const HELD: &str = "held";

static MADE: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
struct Scratch {
    folder: PathBuf,
    held: Option<File>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(self.held.take());
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[derive(Debug)]
struct Running(Option<File>);

impl Turn for Running {}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(file) = &self.0 {
            let _ = file.unlock();
        }
    }
}

impl PassCache for Local {
    fn turn(&self, tree: &str, name: &str) -> Box<dyn Turn> {
        let held = self.entry(tree, name).and_then(|passed| {
            let running = passed.with_extension("running");
            fs::create_dir_all(running.parent()?).ok()?;
            let file = File::create(running).ok()?;
            file.lock().ok()?;
            Some(file)
        });
        Box::new(Running(held))
    }

    fn passed(&self, tree: &str, name: &str, command: &str) -> bool {
        self.entry(tree, name)
            .and_then(|entry| fs::read_to_string(entry).ok())
            .is_some_and(|remembered| remembered == command)
    }

    fn remember(&self, tree: &str, name: &str, command: &str) {
        let Some(entry) = self.entry(tree, name) else {
            return;
        };
        if let Some(folder) = entry.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let _ = fs::write(entry, command);
    }
}
