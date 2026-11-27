use mergelint_model::Sha;
use mergelint_ports::{Checkout, LocalError, PassCache, Ran, Runner, Turn};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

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
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        } else {
            Err(LocalError(format!(
                "git {asked} failed in {}: {}",
                self.folder.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }

    fn index_copied_to(&self, copy: &Path, trusted: Trusted) -> std::io::Result<()> {
        let index = self.folder.join(
            self.git(&["rev-parse", "--git-path", "index"], None)
                .map_err(|error| std::io::Error::other(error.0))?,
        );
        if !index.exists() {
            return Ok(());
        }
        fs::copy(&index, copy)?;
        let written = match trusted {
            Trusted::AsGitDoes => fs::metadata(&index)?.modified()?,
            Trusted::Nothing => SystemTime::UNIX_EPOCH + Duration::from_secs(1),
        };
        File::options()
            .write(true)
            .open(copy)?
            .set_modified(written)
    }

    fn overlooked(&self) -> Result<Overlooked, LocalError> {
        let top = self.git(&["rev-parse", "--show-toplevel"], None)?;
        let listed = self.git(&["-C", &top, "ls-files", "-v", "-z"], None)?;
        let files = listed
            .split('\0')
            .filter_map(|entry| entry.split_once(' '))
            .filter(|(tag, _)| {
                tag.eq_ignore_ascii_case("s") || tag.chars().all(|letter| letter.is_lowercase())
            })
            .map(|(tag, path)| (tag.eq_ignore_ascii_case("s"), path.to_owned()))
            .collect();
        Ok(Overlooked { top, files })
    }

    fn scratch(&self, name: &str) -> Result<PathBuf, LocalError> {
        let kept = self.kept()?;
        fs::create_dir_all(&kept).map_err(|error| {
            LocalError(format!("{} could not be written: {error}", kept.display()))
        })?;
        Ok(kept.join(format!("{name}-{}", std::process::id())))
    }

    fn index_with_nothing_overlooked(
        &self,
        overlooked: &Overlooked,
    ) -> Result<PathBuf, LocalError> {
        let index = self.scratch("index-unmarked")?;
        self.index_copied_to(&index, Trusted::Nothing)
            .map_err(|error| {
                LocalError(format!("{} could not be written: {error}", index.display()))
            })?;
        for unmark in ["--no-assume-unchanged", "--no-skip-worktree"] {
            let mut update = Command::new("git")
                .args([
                    "-C",
                    &overlooked.top,
                    "update-index",
                    unmark,
                    "-z",
                    "--stdin",
                ])
                .env("GIT_INDEX_FILE", &index)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| LocalError(format!("git did not start: {error}")))?;
            if let Some(mut paths) = update.stdin.take() {
                for (_, path) in &overlooked.files {
                    let _ = paths.write_all(path.as_bytes());
                    let _ = paths.write_all(b"\0");
                }
            }
            let updated = update
                .wait()
                .map_err(|error| LocalError(format!("git did not finish: {error}")))?;
            if !updated.success() {
                let _ = fs::remove_file(&index);
                return Err(LocalError(format!(
                    "git could not look at the files marked to be overlooked in {}",
                    overlooked.top
                )));
            }
        }
        Ok(index)
    }

    fn changed_out_of_sight(&self) -> Result<bool, LocalError> {
        let overlooked = self.overlooked()?;
        if overlooked.files.is_empty() {
            return Ok(false);
        }
        let index = self.index_with_nothing_overlooked(&overlooked)?;
        let seen = Command::new("git")
            .args(["-C", &overlooked.top, "status", "--porcelain", "-z"])
            .args(["--untracked-files=no", "--ignore-submodules=none"])
            .env("GIT_INDEX_FILE", &index)
            .stdin(Stdio::null())
            .output();
        let _ = fs::remove_file(&index);
        let seen = seen.map_err(|error| LocalError(format!("git did not start: {error}")))?;
        if !seen.status.success() {
            return Err(LocalError(format!(
                "git status failed in {}: {}",
                overlooked.top,
                String::from_utf8_lossy(&seen.stderr).trim()
            )));
        }
        Ok(String::from_utf8_lossy(&seen.stdout)
            .split('\0')
            .any(|entry| {
                let (how, path) = entry.split_at(entry.len().min(3));
                let not_checked_out = overlooked
                    .files
                    .iter()
                    .any(|(may_be_absent, file)| *may_be_absent && file == path);
                !entry.is_empty() && !(how == " D " && not_checked_out)
            }))
    }

    pub fn origin(&self) -> Option<String> {
        self.git(&["remote", "get-url", "origin"], None).ok()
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
        let index = if overlooked.files.is_empty() {
            let index = self.scratch("index")?;
            self.index_copied_to(&index, Trusted::AsGitDoes)
                .map_err(|error| {
                    LocalError(format!("{} could not be written: {error}", index.display()))
                })?;
            index
        } else {
            self.index_with_nothing_overlooked(&overlooked)?
        };
        let tree = self
            .git(&["-C", &overlooked.top, "add", "--all"], Some(&index))
            .and_then(|_| self.git(&["write-tree"], Some(&index)));
        let _ = fs::remove_file(&index);
        tree
    }
}

impl Runner for Local {
    fn run(&self, command: &str) -> Result<Ran, LocalError> {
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
        })
    }
}

#[derive(Debug)]
struct Overlooked {
    top: String,
    files: Vec<(bool, String)>,
}

#[derive(Debug, Clone, Copy)]
enum Trusted {
    AsGitDoes,
    Nothing,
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
