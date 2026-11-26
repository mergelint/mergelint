#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=tester@example.invalid",
        ])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct Checkout {
    folder: PathBuf,
    tools: PathBuf,
    head: String,
}

fn checkout(name: &str, config: &str) -> Checkout {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    let folder = root.join("repository");
    let tools = root.join("tools");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(&tools).unwrap();
    git(&folder, &["init", "--quiet"]);
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "first"]);
    let head = git(&folder, &["rev-parse", "HEAD"]);
    let pull = format!(
        "{{\"headRefOid\":\"{head}\",\"author\":{{\"login\":\"octo\",\"is_bot\":false}},\"title\":\"t\",\"body\":\"b\",\"comments\":[],\"files\":[],\"changedFiles\":0,\"statusCheckRollup\":[]}}"
    );
    fs::write(root.join("pull.json"), pull).unwrap();
    let script = format!(
        "#!/bin/sh\nif [ \"$2\" = view ]; then /bin/cat '{}'; else printf '%s\\n' \"$@\" > '{}'; fi\n",
        root.join("pull.json").display(),
        root.join("commented").display()
    );
    let program = tools.join("gh");
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    Checkout {
        folder,
        tools,
        head,
    }
}

impl Checkout {
    fn check(&self) -> Output {
        self.run(&["check", "7"])
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.tools.display(),
            std::env::var("PATH").unwrap()
        );
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .args(arguments)
            .current_dir(&self.folder)
            .env("PATH", path)
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .output()
            .unwrap()
    }

    fn commented(&self) -> Option<String> {
        fs::read_to_string(self.tools.with_file_name("commented")).ok()
    }
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn passing_checks_are_recorded_on_the_pull_request_at_the_head() {
    let checkout = checkout(
        "check-passes",
        "[checks.files]\nrun = \"ls mergelint.toml\"\n",
    );
    let output = checkout.check();
    assert_eq!(
        text(output.stdout),
        format!(
            "ran and passed: files\nchecks passed at {}; recorded\n",
            checkout.head
        )
    );
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "pr\ncomment\n--body\n<!--\nmergelint-checks sha={} result=pass\n-->\n### ✅ Checks passed\n",
            checkout.head
        )),
        "{commented}"
    );
    assert!(commented.contains("| `files` | `ls mergelint.toml` | ✅ passed |\n"));
    assert!(commented.ends_with("</sub>\n\n--\n7\n"), "{commented}");
}

#[test]
fn a_failing_check_shows_its_output_exits_1_and_is_recorded_as_failed() {
    let config = "[checks.files]\nrun = \"ls mergelint.toml\"\n\n[checks.missing]\nrun = \"echo looking; ls no-such-file\"\n";
    let checkout = checkout("check-fails", config);
    let output = checkout.check();
    let shown = text(output.stdout);
    assert!(
        shown.starts_with("---- missing: echo looking; ls no-such-file\nlooking\n"),
        "{shown}"
    );
    assert!(shown.contains("no-such-file"), "{shown}");
    assert!(
        shown.ends_with(&format!(
            "checks failed at {}: missing; recorded\n",
            checkout.head
        )),
        "{shown}"
    );
    assert_eq!(output.status.code(), Some(1));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.contains(&format!(
            "<!--\nmergelint-checks sha={} result=fail\n-->\n### ❌ Checks failed\n",
            checkout.head
        )),
        "{commented}"
    );
    assert!(commented.contains(
        "| `files` | `ls mergelint.toml` | ✅ passed |\n| `missing` | `echo looking; ls no-such-file` | ❌ failed |\n"
    ));
    assert!(
        commented.contains("The output is not posted here"),
        "{commented}"
    );
    assert!(!commented.contains("No such file"), "{commented}");
}

#[test]
fn a_checkout_with_uncommitted_changes_is_refused_and_nothing_is_recorded() {
    let checkout = checkout("check-dirty", "[checks.files]\nrun = \"ls\"\n");
    fs::write(checkout.folder.join("scratch.txt"), "wip\n").unwrap();
    let output = checkout.check();
    assert!(output.stdout.is_empty());
    assert_eq!(
        text(output.stderr),
        format!(
            "mergelint: this checkout has changes that are not in {}; commit or stash them, because a record names a commit and must be about exactly its files\n",
            checkout.head
        )
    );
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(checkout.commented(), None);
}

#[test]
fn a_file_without_checks_is_an_error_and_nothing_is_recorded() {
    let checkout = checkout("check-none", "extends = []\n");
    let output = checkout.check();
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint.toml declares no checks; add [checks.<name>] with a command to run\n"
    );
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(checkout.commented(), None);
}

#[test]
fn without_a_pull_request_the_checks_run_on_work_in_progress_and_nothing_is_recorded() {
    let config = "[checks.scratch]\nrun = \"ls scratch.txt\"\n";
    let checkout = checkout("check-tries", config);
    let before = checkout.run(&["check"]);
    assert_eq!(before.status.code(), Some(1));
    assert!(text(before.stdout).ends_with("checks failed: scratch; nothing was recorded\n"));
    fs::write(checkout.folder.join("scratch.txt"), "wip\n").unwrap();
    let after = checkout.run(&["check"]);
    assert_eq!(
        text(after.stdout),
        "ran and passed: scratch\nchecks passed; nothing was recorded\n"
    );
    assert_eq!(after.status.code(), Some(0));
    assert_eq!(checkout.commented(), None);
}

fn runs(checkout: &Checkout) -> usize {
    fs::read_to_string(checkout.tools.with_file_name("ran"))
        .map(|log| log.lines().count())
        .unwrap_or(0)
}

#[test]
fn a_check_that_passed_on_these_files_is_not_run_again_until_they_change() {
    let checkout = checkout(
        "check-reuses",
        "[checks.slow]\nrun = \"echo ran >> ../ran\"\n",
    );
    assert_eq!(
        text(checkout.run(&["check"]).stdout),
        "ran and passed: slow\nchecks passed; nothing was recorded\n"
    );
    assert_eq!(
        text(checkout.run(&["check"]).stdout),
        "not run again, passed earlier on exactly these files: slow (--fresh runs them)\nchecks passed; nothing was recorded\n"
    );
    assert_eq!(runs(&checkout), 1);
    let recorded = checkout.check();
    assert!(
        text(recorded.stdout).ends_with(&format!("checks passed at {}; recorded\n", checkout.head))
    );
    assert_eq!(runs(&checkout), 1);
    assert!(checkout.commented().unwrap().contains("result=pass"));
    checkout.run(&["check", "--fresh"]);
    assert_eq!(runs(&checkout), 2);
    fs::write(checkout.folder.join("scratch.txt"), "wip\n").unwrap();
    checkout.run(&["check"]);
    assert_eq!(runs(&checkout), 3);
}

#[test]
fn a_verdict_is_written_to_the_pull_request_at_the_head() {
    let checkout = checkout("verdict-writes", "extends = []\n");
    let output = checkout.run(&["verdict", "7", "PASS+NOTES", "--by", "verifier"]);
    assert_eq!(
        text(output.stdout),
        format!("recorded PASS+NOTES at {} by verifier\n", checkout.head)
    );
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "pr\ncomment\n--body\n<!--\nmergelint-verdict sha={} verdict=PASS+NOTES by=verifier\n-->\n### ✅ Verdict: PASS+NOTES\n\n`verifier` verified commit `",
            checkout.head
        )),
        "{commented}"
    );
}

#[test]
fn a_word_that_is_not_a_verdict_is_refused_and_nothing_is_written() {
    let checkout = checkout("verdict-refuses", "extends = []\n");
    let output = checkout.run(&["verdict", "7", "pass"]);
    assert_eq!(
        text(output.stderr),
        "mergelint: pass is not a verdict; use PASS, PASS+NOTES, FAIL, cannot-run or not-run\n"
    );
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(checkout.commented(), None);
}

#[test]
fn a_submit_names_the_author_on_the_pull_request() {
    let checkout = checkout("submit-writes", "extends = []\n");
    let output = checkout.run(&["submit", "7", "--by", "worker"]);
    assert_eq!(
        text(output.stdout),
        format!("recorded worker as the author at {}\n", checkout.head)
    );
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "pr\ncomment\n--body\n<!--\nmergelint-submit sha={} by=worker\n-->\n### 📝 Author: `worker`\n",
            checkout.head
        )),
        "{commented}"
    );
}

#[test]
fn a_check_recorded_with_by_names_the_author_in_the_same_comment() {
    let checkout = checkout("check-by", "[checks.files]\nrun = \"ls mergelint.toml\"\n");
    let output = checkout.run(&["check", "7", "--by", "worker", "--fresh"]);
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.contains(&format!(
            "<!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass\n-->\n",
            head = checkout.head
        )),
        "{commented}"
    );
    assert!(
        commented.contains("The author of this change is `worker`."),
        "{commented}"
    );
}
