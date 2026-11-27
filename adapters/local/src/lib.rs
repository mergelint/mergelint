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

    fn changed_out_of_sight(&self) -> Result<bool, LocalError> {
        let top = self.git(&["rev-parse", "--show-toplevel"], None)?;
        let listed = self.git(&["-C", &top, "ls-files", "-v", "-z"], None)?;
        let marked: Vec<(&str, &str)> = listed
            .split('\0')
            .filter_map(|entry| entry.split_once(' '))
            .filter(|(tag, _)| {
                tag.eq_ignore_ascii_case("s") || tag.chars().all(|letter| letter.is_lowercase())
            })
            .collect();
        if marked.is_empty() {
            return Ok(false);
        }
        let kept = self.kept()?;
        let failed = |error: std::io::Error| {
            LocalError(format!("{} could not be written: {error}", kept.display()))
        };
        fs::create_dir_all(&kept).map_err(failed)?;
        let unmarked = kept.join(format!("index-unmarked-{}", std::process::id()));
        self.index_copied_to(&unmarked, Trusted::Nothing)
            .map_err(failed)?;
        let seen = self.seen_unmarked(&top, &unmarked, &marked);
        let _ = fs::remove_file(&unmarked);
        let not_checked_out: Vec<&str> = marked
            .iter()
            .filter(|(tag, _)| tag.eq_ignore_ascii_case("s"))
            .map(|(_, path)| *path)
            .collect();
        Ok(seen?.split('\0').any(|entry| {
            let (how, path) = entry.split_at(entry.len().min(3));
            !entry.is_empty() && !(how == " D " && not_checked_out.contains(&path))
        }))
    }

    fn seen_unmarked(
        &self,
        top: &str,
        index: &Path,
        marked: &[(&str, &str)],
    ) -> Result<String, LocalError> {
        for unmark in ["--no-assume-unchanged", "--no-skip-worktree"] {
            let mut update = Command::new("git")
                .args(["-C", top, "update-index", unmark, "-z", "--stdin"])
                .env("GIT_INDEX_FILE", index)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|error| LocalError(format!("git did not start: {error}")))?;
            if let Some(mut paths) = update.stdin.take() {
                for (_, path) in marked {
                    let _ = paths.write_all(path.as_bytes());
                    let _ = paths.write_all(b"\0");
                }
            }
            let updated = update
                .wait()
                .map_err(|error| LocalError(format!("git did not finish: {error}")))?;
            if !updated.success() {
                return Err(LocalError(format!(
                    "git could not look at the files marked to be overlooked in {top}"
                )));
            }
        }
        let seen = Command::new("git")
            .args(["-C", top, "status", "--porcelain", "-z"])
            .args(["--untracked-files=no", "--ignore-submodules=none"])
            .env("GIT_INDEX_FILE", index)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| LocalError(format!("git did not start: {error}")))?;
        if seen.status.success() {
            Ok(String::from_utf8_lossy(&seen.stdout).into_owned())
        } else {
            Err(LocalError(format!(
                "git status failed in {top}: {}",
                String::from_utf8_lossy(&seen.stderr).trim()
            )))
        }
    }

    pub fn origin(&self) -> Option<String> {
        self.git(&["remote", "get-url", "origin"], None).ok()
    }

    fn kept(&self) -> Result<PathBuf, LocalError> {
        let common = self.git(&["rev-parse", "--git-common-dir"], None)?;
        Ok(self.folder.join(common).join("mergelint"))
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
        let kept = self.kept()?;
        let failed = |error: std::io::Error| {
            LocalError(format!("{} could not be written: {error}", kept.display()))
        };
        fs::create_dir_all(&kept).map_err(failed)?;
        let scratch = kept.join(format!("index-{}", std::process::id()));
        self.index_copied_to(&scratch, Trusted::AsGitDoes)
            .map_err(failed)?;
        let tree = self
            .git(&["add", "--all"], Some(&scratch))
            .and_then(|_| self.git(&["write-tree"], Some(&scratch)));
        let _ = fs::remove_file(&scratch);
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
