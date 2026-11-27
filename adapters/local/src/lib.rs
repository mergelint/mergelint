use mergelint_model::Sha;
use mergelint_ports::{Checkout, LocalError, PassCache, Ran, Runner, Turn};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

    fn scratch(&self, name: &str) -> Result<PathBuf, LocalError> {
        let kept = self.kept()?;
        fs::create_dir_all(&kept).map_err(|error| {
            LocalError(format!("{} could not be written: {error}", kept.display()))
        })?;
        Ok(kept.join(format!("{name}-{}", std::process::id())))
    }

    fn index_that_overlooks_nothing(
        &self,
        name: &str,
        overlooked: &Overlooked,
    ) -> Result<PathBuf, LocalError> {
        let index = self.scratch(name)?;
        self.index_copied_to(&index).map_err(|error| {
            LocalError(format!("{} could not be written: {error}", index.display()))
        })?;
        if overlooked.there.is_empty() {
            return Ok(index);
        }
        let forgotten = self.forgotten_in(&index, overlooked);
        if forgotten.is_err() {
            let _ = fs::remove_file(&index);
        }
        forgotten.map(|()| index)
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
        let index = self.index_that_overlooks_nothing("index-unmarked", &overlooked)?;
        let mut asked = vec!["-C", &overlooked.top, "--no-optional-locks"];
        asked.extend(NOTHING_ASSUMED);
        asked.extend(["status", "--porcelain", "-z"]);
        asked.extend(["--untracked-files=no", "--ignore-submodules=none"]);
        let seen = self.git_said(&asked, Some(&index));
        let _ = fs::remove_file(&index);
        Ok(!seen?.is_empty())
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
        let index = self.index_that_overlooks_nothing("index", &overlooked)?;
        let mut asked = vec!["-C", &overlooked.top];
        asked.extend(NOTHING_ASSUMED);
        asked.extend(["add", "--all", "--sparse"]);
        let tree = self
            .git(&asked, Some(&index))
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

const NOTHING_ASSUMED: [&str; 2] = ["-c", "core.ignoreStat=false"];

#[derive(Debug)]
struct Overlooked {
    top: String,
    there: HashSet<Vec<u8>>,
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
