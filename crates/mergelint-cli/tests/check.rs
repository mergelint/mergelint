#![cfg(unix)]

use mergelint_fakes::github::{
    Commit, Pull, comment, commit_files, compared, compared_through, own,
};
use mergelint_fakes::{fresh_folder, github_cli};
use serde_json::Value;
use std::fs;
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
    root: PathBuf,
    folder: PathBuf,
    tools: PathBuf,
    head: String,
}

fn checkout(name: &str, config: &str) -> Checkout {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let folder = root.join("repository");
    let tools = root.join("tools");
    fs::create_dir_all(&folder).unwrap();
    github_cli(&tools, &root).unwrap();
    git(&folder, &["init", "--quiet"]);
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "first"]);
    let head = git(&folder, &["rev-parse", "HEAD"]);
    let mut pull = Pull::at(&head);
    pull.title = "t".to_owned();
    pull.body = "b".to_owned();
    fs::write(root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![just_written(&head)];
    fs::write(root.join("graphql-after.json"), pull.reply()).unwrap();
    Checkout {
        root,
        folder,
        tools,
        head,
    }
}

fn just_written(head: &str) -> Value {
    comment(
        "octo",
        "OWNER",
        &format!("<!--\nmergelint-checks sha={head} result=pass\n-->\n### Checks passed"),
        "50",
    )
}

impl Checkout {
    fn check(&self) -> Output {
        self.run(&["check", "7"])
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.run_in(&self.folder, arguments)
    }

    fn run_in(&self, folder: &Path, arguments: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.tools.display(),
            std::env::var("PATH").unwrap()
        );
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .args(arguments)
            .current_dir(folder)
            .env("PATH", path)
            .env("GITHUB_REPOSITORY", "acme/widgets")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .output()
            .unwrap()
    }

    fn commented(&self) -> Option<String> {
        let posted = fs::read_to_string(self.root.join("posted")).ok()?;
        let body: Value = serde_json::from_str(&posted).unwrap();
        Some(body["body"].as_str().unwrap().to_owned())
    }

    fn posted_to(&self) -> String {
        fs::read_to_string(self.root.join("posted-to")).unwrap()
    }
}

fn timed(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("ms=") {
        out.push_str(&rest[..at + 3]);
        rest = &rest[at + 3..];
        let digits = rest.len()
            - rest
                .trim_start_matches(|digit: char| digit.is_ascii_digit())
                .len();
        if digits > 0 {
            out.push('N');
        }
        rest = &rest[digits..];
    }
    out.push_str(rest);
    out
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
            "ran and passed: files\nnow: it can merge.\nchecks passed at {}; recorded\n",
            checkout.head
        )
    );
    assert_eq!(output.status.code(), Some(0));
    let commented = timed(&checkout.commented().unwrap());
    assert!(
        commented.starts_with(&format!(
            "<!--\nmergelint-checks sha={head} result=pass check=files ms=N\nmergelint-checks sha={head} result=pass ms=N\n-->\n### ✅ Checks passed\n",
            head = checkout.head
        )),
        "{commented}"
    );
    assert!(commented.contains("| `files` | `ls mergelint.toml` | ✅ passed in "));
    assert!(commented.ends_with("</sub>\n"), "{commented}");
    assert_eq!(
        checkout.posted_to(),
        "api\nrepos/acme/widgets/issues/7/comments\n--method\nPOST\n--input\n-\n"
    );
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
    let commented = timed(&checkout.commented().unwrap());
    assert!(
        commented.contains(&format!(
            "<!--\nmergelint-checks sha={head} result=pass check=files ms=N\nmergelint-checks sha={head} result=fail check=missing ms=N\nmergelint-checks sha={head} result=fail ms=N\n-->\n### ❌ Checks failed\n",
            head = checkout.head
        )),
        "{commented}"
    );
    assert!(commented.contains("| `files` | `ls mergelint.toml` | ✅ passed in "));
    assert!(commented.contains("| `missing` | `echo looking; ls no-such-file` | ❌ failed in "));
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
    fs::read_to_string(checkout.root.join("ran"))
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
        format!(
            "now: it can merge.\nrecorded PASS+NOTES at {} by verifier\n",
            checkout.head
        )
    );
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "<!--\nmergelint-verdict sha={} verdict=PASS+NOTES by=verifier\n-->\n### ✅ Verdict: PASS+NOTES\n\n`verifier` verified commit `",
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
        "mergelint: pass is not a verdict for 7; use PASS, PASS+NOTES, FAIL, cannot-run or not-run\n"
    );
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(checkout.commented(), None);
}

#[test]
fn a_submit_names_the_author_on_the_pull_request() {
    let checkout = checkout("submit-writes", "extends = []\n");
    let output = checkout.run(&["submit", "7", "--by", "worker"]);
    assert_eq!(
        text(output.stdout),
        format!(
            "now: it can merge.\nrecorded worker as the author at {}\n",
            checkout.head
        )
    );
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "<!--\nmergelint-submit sha={} by=worker\n-->\n### 📝 Author: `worker`\n",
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
    let commented = timed(&checkout.commented().unwrap());
    assert!(
        commented.contains(&format!(
            "<!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass check=files ms=N\nmergelint-checks sha={head} result=pass ms=N\n-->\n",
            head = checkout.head
        )),
        "{commented}"
    );
    assert!(
        commented.contains("The author of this change is `worker`."),
        "{commented}"
    );
}

fn commit_checkout(name: &str, config: &str, comments: Vec<Value>) -> Checkout {
    let checkout = checkout(name, config);
    let mut commit = Commit::at(&checkout.head);
    commit.comments = comments;
    fs::write(checkout.root.join("graphql.json"), commit.reply()).unwrap();
    commit.comments.push(just_written(&checkout.head));
    fs::write(checkout.root.join("graphql-after.json"), commit.reply()).unwrap();
    fs::write(
        checkout.root.join("rest.json"),
        commit_files(&["mergelint.toml"]),
    )
    .unwrap();
    fs::write(
        checkout.root.join("compare.json"),
        compared(1, &"a".repeat(40), &["mergelint.toml"]),
    )
    .unwrap();
    checkout
}

#[test]
fn a_commit_without_a_pull_request_is_checked_and_recorded_on_the_commit() {
    let checkout = commit_checkout(
        "check-commit",
        "[checks.files]\nrun = \"ls mergelint.toml\"\n",
        Vec::new(),
    );
    let output = checkout.run(&["check", "HEAD", "--by", "worker"]);
    assert_eq!(
        text(output.stdout),
        format!(
            "ran and passed: files\nnow: it can merge.\nchecks passed at {}; recorded\n",
            checkout.head
        )
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        checkout.posted_to(),
        format!(
            "api\nrepos/acme/widgets/commits/{}/comments\n--method\nPOST\n--input\n-\n",
            checkout.head
        )
    );
    assert!(timed(&checkout.commented().unwrap()).starts_with(&format!(
        "<!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass check=files since={parent} ms=N\nmergelint-checks sha={head} result=pass since={parent} ms=N\n-->\n",
        head = checkout.head,
        parent = "9".repeat(40)
    )));
}

#[test]
fn a_verdict_can_be_recorded_on_a_commit_by_its_full_hash() {
    let checkout = commit_checkout("verdict-commit", "extends = []\n", Vec::new());
    let output = checkout.run(&["verdict", &checkout.head, "PASS", "--by", "verifier"]);
    assert_eq!(
        text(output.stdout),
        format!(
            "now: it can merge.\nrecorded PASS at {} by verifier\n",
            checkout.head
        )
    );
    assert!(checkout.posted_to().contains(&format!(
        "repos/acme/widgets/commits/{}/comments",
        checkout.head
    )));
    assert!(checkout.commented().unwrap().starts_with(&format!(
        "<!--\nmergelint-verdict sha={head} verdict=PASS by=verifier since={parent}\n-->\n",
        head = checkout.head,
        parent = "9".repeat(40)
    )));
}

#[test]
fn a_verdict_is_recorded_with_the_depth_the_repository_asks_of_the_change() {
    let config =
        "extends = []\n\n[[verify]]\nname = \"light\"\nonly = [\"*.toml\"]\nask = \"Read it.\"\n";
    let checkout = commit_checkout("verdict-depth", config, Vec::new());
    fs::write(
        checkout.root.join("rest.json"),
        commit_files(&["Cargo.toml"]),
    )
    .unwrap();
    fs::write(
        checkout.root.join("compare.json"),
        compared(1, &"a".repeat(40), &["Cargo.toml"]),
    )
    .unwrap();
    let output = checkout.run(&["verdict", "HEAD", "PASS", "--by", "verifier"]);
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "<!--\nmergelint-verdict sha={head} verdict=PASS by=verifier since={parent} depth=light\n-->\n",
            head = checkout.head,
            parent = "9".repeat(40)
        )),
        "{commented}"
    );
    assert!(
        commented.contains("This change asks to be verified at the depth `light`: Read it.\n"),
        "{commented}"
    );
}

#[test]
fn starting_to_verify_says_so_when_where_the_change_stands_cannot_be_worked_out() {
    let checkout = checkout(
        "verify-start-unsaid",
        "extends = [\"mergelint/no-such-preset\"]\n",
    );
    let head = checkout.head.clone();
    let mut pull = Pull::at(&head);
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![comment(
        "octo",
        "OWNER",
        &format!("<!--\nmergelint-verify-start sha={head} by=verifier-a\n-->\n### Verifying"),
        "50",
    )];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let output = checkout.run(&["verify-start", "7", "--by", "verifier-a"]);
    assert_eq!(
        text(output.stderr),
        "mergelint: the record is written, but where the change stands is not said: the rules in mergelint.toml could not be resolved; ask `mergelint next`\n"
    );
    assert_eq!(
        text(output.stdout),
        format!(
            "started: verifier-a is verifying {head}; record the verdict with `mergelint verdict 7 <verdict> --by verifier-a --head {head}`\n"
        )
    );
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn starting_to_verify_head_names_the_commit_it_stands_for_in_the_verdict_it_asks_for() {
    let config = "extends = [\"mergelint/recommended\"]\n";
    let checkout = commit_checkout("verify-start-head", config, Vec::new());
    let head = checkout.head.clone();
    let mut commit = Commit::at(&head);
    commit.comments = vec![comment(
        "octo",
        "OWNER",
        &format!("<!--\nmergelint-verify-start sha={head} by=verifier-a\n-->\n### Verifying"),
        "50",
    )];
    fs::write(checkout.root.join("graphql-after.json"), commit.reply()).unwrap();
    let output = checkout.run(&["verify-start", "HEAD", "--by", "verifier-a"]);
    let shown = text(output.stdout);
    assert!(
        shown.ends_with(&format!(
            "started: verifier-a is verifying {head}; record the verdict with `mergelint verdict {head} <verdict> --by verifier-a --head {head}`\n"
        )),
        "{shown}"
    );
}

#[test]
fn starting_to_verify_is_recorded_on_the_change_and_says_what_is_asked() {
    let config = "extends = [\"mergelint/recommended\"]\n\n[[verify]]\nname = \"light\"\nonly = [\"*.toml\"]\nask = \"Read it.\"\n";
    let checkout = checkout("verify-start", config);
    let head = checkout.head.clone();
    let mut pull = Pull::at(&head);
    pull.files = vec!["Cargo.toml".to_owned()];
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![comment(
        "octo",
        "OWNER",
        &format!("<!--\nmergelint-verify-start sha={head} by=verifier-a\n-->\n### Verifying"),
        "50",
    )];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let output = checkout.run(&["verify-start", "7", "--by", "verifier-a"]);
    assert_eq!(text(output.stderr), "");
    assert_eq!(
        text(output.stdout),
        format!(
            "now: it cannot merge yet. Next, the author: run `mergelint check 7` in a clean checkout of the head.\ndepth: light (Read it.)\nstarted: verifier-a is verifying {head}; record the verdict with `mergelint verdict 7 <verdict> --by verifier-a --head {head}`\n"
        )
    );
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "<!--\nmergelint-verify-start sha={head} by=verifier-a\n-->\n### 🔎 Verifying: `verifier-a`\n"
        )),
        "{commented}"
    );
    assert!(
        commented.contains("This change asks to be verified at the depth `light`: Read it.\n"),
        "{commented}"
    );
}

#[test]
fn land_moves_the_default_branch_forward_to_a_commit_that_can_merge() {
    let checkout = commit_checkout(
        "land-commit",
        "extends = [\"mergelint/recommended\"]\n",
        Vec::new(),
    );
    let head = checkout.head.clone();
    let mut commit = Commit::at(&head);
    commit.comments = vec![
        comment(
            "octo",
            "MEMBER",
            &format!("mergelint-checks sha={head} result=pass"),
            "10",
        ),
        comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-verdict sha={head} verdict=PASS by=verifier"),
            "11",
        ),
    ];
    fs::write(checkout.root.join("graphql.json"), commit.reply()).unwrap();
    fs::write(checkout.root.join("graphql-after.json"), commit.reply()).unwrap();
    fs::write(
        checkout.root.join("moved.json"),
        format!("{{\"object\":{{\"sha\":\"{head}\"}}}}"),
    )
    .unwrap();
    let output = checkout.run(&["land", "HEAD"]);
    assert_eq!(text(output.stderr), "");
    assert_eq!(text(output.stdout), format!("landed {head}; recorded\n"));
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(checkout.root.join("moved-to")).unwrap(),
        "api\nrepos/acme/widgets/git/refs/heads/main\n--method\nPATCH\n--input\n-\n"
    );
    let asked_for: Value =
        serde_json::from_str(&fs::read_to_string(checkout.root.join("moved")).unwrap()).unwrap();
    assert_eq!(
        asked_for,
        serde_json::json!({ "sha": head, "force": false })
    );
    assert!(checkout.commented().unwrap().starts_with(&format!(
        "<!--\nmergelint-landed sha={head} as={head}\n-->\n### 🚀 Landed\n\nThe account that wrote this comment moved the default branch forward to commit `{}`.",
        &head[..12]
    )));
}

#[test]
fn a_commit_is_judged_from_the_records_in_its_own_comments() {
    let config = "extends = [\"mergelint/recommended\", \"pstack/recommended\"]\n";
    let bare = commit_checkout("judge-commit-bare", config, Vec::new());
    let before = bare.run(&["next", "HEAD", "--as", "author"]);
    assert_eq!(
        text(before.stdout),
        format!(
            "do: run `mergelint check {head}` in a clean checkout of the head (no checks were recorded at head {head})\n",
            head = bare.head
        )
    );
    let recorded = commit_checkout("judge-commit", config, Vec::new());
    let head = recorded.head.clone();
    let comments = vec![
        comment(
            "octo",
            "OWNER",
            &format!(
                "<!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass\n-->\n### Checks passed"
            ),
            "05",
        ),
        comment(
            "octo",
            "OWNER",
            &format!(
                "<!--\nmergelint-verdict sha={head} verdict=PASS by=verifier\n-->\n### Verdict"
            ),
            "10",
        ),
    ];
    let mut commit = Commit::at(&head);
    commit.comments = comments;
    fs::write(recorded.root.join("graphql.json"), commit.reply()).unwrap();
    let output = recorded.run(&["can-merge", &head]);
    assert_eq!(text(output.stdout), "can merge\n");
    assert_eq!(output.status.code(), Some(0));
}

fn patched(checkout: &Checkout) -> String {
    let patched = fs::read_to_string(checkout.root.join("patched")).unwrap();
    let body: Value = serde_json::from_str(&patched).unwrap();
    body["body"].as_str().unwrap().to_owned()
}

#[test]
fn the_comment_is_completed_with_where_the_change_stands_and_older_records_are_retired() {
    let config =
        "extends = [\"mergelint/recommended\"]\n\n[checks.files]\nrun = \"ls mergelint.toml\"\n";
    let checkout = checkout("check-settles", config);
    let old = "a".repeat(40);
    let mut pull = Pull::at(&checkout.head);
    pull.comments = vec![
        comment(
            "octo",
            "OWNER",
            &format!("mergelint-checks sha={old} result=pass"),
            "01",
        ),
        comment(
            "octo",
            "OWNER",
            &format!("mergelint-checks sha={} result=pass", checkout.head),
            "02",
        ),
    ];
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments.push(just_written(&checkout.head));
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let output = checkout.check();
    let shown = text(output.stdout);
    assert!(
        shown.contains(&format!("now: it cannot merge yet. Next, the verifier: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head {}`.\n", checkout.head)),
        "{shown}"
    );
    assert_eq!(
        fs::read_to_string(checkout.root.join("patched-to")).unwrap(),
        "api\nrepos/acme/widgets/issues/comments/41\n--method\nPATCH\n--input\n-\n"
    );
    let amended = patched(&checkout);
    assert!(
        amended.starts_with("<!--\nmergelint-checks sha="),
        "{amended}"
    );
    assert!(
        amended.contains(
            "**Where this stands, as of this record:** it cannot merge yet. Next, the verifier:"
        ),
        "{amended}"
    );
    let asked = fs::read_to_string(checkout.root.join("bodies")).unwrap();
    assert!(asked.contains("classifier: OUTDATED"), "{asked}");
    assert!(asked.contains("\"id\":\"comment-01\""), "{asked}");
    assert!(!asked.contains("\"id\":\"comment-02\""), "{asked}");
}

#[test]
fn a_verdict_carries_notes_from_a_file_in_the_same_comment() {
    let checkout = checkout("verdict-notes", "extends = []\n");
    let notes = checkout.root.join("notes.md");
    fs::write(&notes, "Ran the suite: 188 passed.\n").unwrap();
    let output = checkout.run(&[
        "verdict",
        "7",
        "PASS+NOTES",
        "--notes",
        notes.to_str().unwrap(),
        "--by",
        "verifier",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let commented = checkout.commented().unwrap();
    assert!(
        commented.contains("#### What was verified\n\nRan the suite: 188 passed.\n\n"),
        "{commented}"
    );
    let missing = checkout.run(&["verdict", "7", "PASS", "--notes", "/nonexistent/notes.md"]);
    assert_eq!(missing.status.code(), Some(3));
    assert!(
        text(missing.stderr)
            .starts_with("mergelint: the notes in /nonexistent/notes.md could not be read")
    );
}

#[test]
fn show_prints_what_a_passing_check_printed() {
    let checkout = checkout(
        "check-shows",
        "[checks.files]\nrun = \"echo counted: 3 files\"\n",
    );
    assert_eq!(
        text(checkout.run(&["check", "--show"]).stdout),
        "---- files: echo counted: 3 files (passed)\ncounted: 3 files\nran and passed: files\nchecks passed; nothing was recorded\n"
    );
    assert_eq!(
        text(checkout.run(&["check", "--fresh"]).stdout),
        "ran and passed: files\nchecks passed; nothing was recorded\n"
    );
}

#[test]
fn a_forge_that_does_not_show_the_new_record_yet_gets_no_claim_about_where_things_stand() {
    let checkout = checkout(
        "check-stale",
        "[checks.files]\nrun = \"ls mergelint.toml\"\n",
    );
    fs::remove_file(checkout.root.join("graphql-after.json")).unwrap();
    let output = checkout.check();
    assert_eq!(
        text(output.stdout),
        format!(
            "ran and passed: files\nchecks passed at {}; recorded\n",
            checkout.head
        )
    );
    assert_eq!(
        text(output.stderr),
        "mergelint: the record is written, but where the change stands is not said: the forge does not show the new record yet; ask `mergelint next`\n"
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(checkout.commented().is_some());
    assert!(!checkout.root.join("patched").exists());
}

#[test]
fn a_file_whose_rules_cannot_be_resolved_does_not_stop_a_check_from_being_recorded() {
    let config = "extends = [\"nope/none\"]\n\n[checks.files]\nrun = \"ls mergelint.toml\"\n";
    let checkout = checkout("check-unruled", config);
    let output = checkout.check();
    assert_eq!(output.status.code(), Some(0));
    assert!(text(output.stderr).contains("the rules in mergelint.toml could not be resolved"),);
    assert!(checkout.commented().unwrap().contains("result=pass"));
}

#[test]
fn a_file_git_was_told_not_to_show_still_makes_the_checkout_unfit_to_record_from() {
    let checkout = checkout("check-hidden-file", "[checks.files]\nrun = \"ls\"\n");
    git(
        &checkout.folder,
        &["config", "status.showUntrackedFiles", "no"],
    );
    fs::write(checkout.folder.join("left-behind.py"), "print(1)\n").unwrap();
    assert_eq!(git(&checkout.folder, &["status", "--porcelain"]), "");
    let output = checkout.check();
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        text(output.stderr),
        format!(
            "mergelint: this checkout has changes that are not in {}; commit or stash them, because a record names a commit and must be about exactly its files\n",
            checkout.head
        )
    );
    assert!(checkout.commented().is_none());
}

fn with_a_tracked_word(name: &str, config: &str) -> Checkout {
    let checkout = checkout(name, config);
    fs::write(checkout.folder.join("word.txt"), "bad\n").unwrap();
    fs::create_dir_all(checkout.folder.join("nested")).unwrap();
    fs::write(checkout.folder.join("nested/mergelint.toml"), config).unwrap();
    git(&checkout.folder, &["add", "."]);
    git(
        &checkout.folder,
        &["commit", "--quiet", "--message", "a word"],
    );
    let head = git(&checkout.folder, &["rev-parse", "HEAD"]);
    let mut pull = Pull::at(&head);
    pull.title = "t".to_owned();
    pull.body = "b".to_owned();
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![just_written(&head)];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    Checkout { head, ..checkout }
}

#[test]
fn a_pass_made_while_an_overlooked_file_was_changed_is_not_taken_for_a_pass_without_it() {
    for (name, overlook, left_there) in [
        (
            "check-overlooked-marked",
            &["update-index", "--skip-worktree", "word.txt"][..],
            true,
        ),
        (
            "check-overlooked-sparse",
            &["sparse-checkout", "set", "--no-cone", "/*", "!/word.txt"],
            false,
        ),
    ] {
        let checkout =
            with_a_tracked_word(name, "[checks.word]\nrun = \"grep -qs good word.txt\"\n");
        let word = checkout.folder.join("word.txt");
        git(&checkout.folder, overlook);
        assert_eq!(word.exists(), left_there, "{name}");
        fs::write(&word, "good\n").unwrap();
        let passed = checkout.run(&["check"]);
        assert_eq!(
            passed.status.code(),
            Some(0),
            "{name}: {}",
            text(passed.stdout)
        );
        if left_there {
            fs::write(&word, "bad\n").unwrap();
        } else {
            fs::remove_file(&word).unwrap();
        }
        let again = checkout.run(&["check"]);
        assert_eq!(
            text(again.stdout),
            "---- word: grep -qs good word.txt\n\nchecks failed: word; nothing was recorded\n",
            "{name}"
        );
        assert_eq!(again.status.code(), Some(1), "{name}");
    }
}

#[test]
fn a_checkout_is_looked_at_whole_from_a_folder_inside_it() {
    let checkout = with_a_tracked_word(
        "check-from-inside",
        "[checks.files]\nrun = \"ls mergelint.toml\"\n",
    );
    let inside = Checkout {
        folder: checkout.folder.join("nested"),
        ..checkout
    };
    let top = inside.folder.parent().unwrap().to_path_buf();
    git(&top, &["update-index", "--assume-unchanged", "word.txt"]);
    let unchanged = inside.check();
    assert_eq!(text(unchanged.stderr), "");
    assert_eq!(unchanged.status.code(), Some(0));
    fs::write(top.join("word.txt"), "sad\n").unwrap();
    let changed = inside.check();
    assert_eq!(changed.status.code(), Some(3));
    assert_eq!(
        text(changed.stderr),
        format!(
            "mergelint: this checkout has changes that are not in {}; commit or stash them, because a record names a commit and must be about exactly its files\n",
            inside.head
        )
    );
}

#[test]
fn a_verdict_says_whether_it_is_about_the_whole_change_or_what_changed_since_an_earlier_one() {
    let building = "extends = []\n\n[records]\nreverify = \"since-last-verdict\"\n\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\n\n[[verify]]\nname = \"full\"\n";
    let earlier = "a".repeat(40);
    for (name, extra, about, written) in [
        (
            "verdict-builds",
            &[][..],
            format!(", about what changed since {earlier}"),
            format!(" depth=light after={earlier}\n"),
        ),
        (
            "verdict-whole",
            &["--whole"],
            ", about the whole change".to_owned(),
            " depth=light\n".to_owned(),
        ),
    ] {
        let checkout = commit_checkout(name, building, Vec::new());
        let mut failed = Commit::at(&earlier);
        failed.comments = vec![comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-verdict sha={earlier} verdict=FAIL by=verifier depth=full"),
            "01",
        )];
        fs::write(checkout.root.join("before.json"), own(&[&failed])).unwrap();
        fs::write(
            checkout.root.join("compare.json"),
            compared_through(
                &"9".repeat(40),
                &[&earlier, &checkout.head],
                &["docs/commands.md"],
            ),
        )
        .unwrap();
        let mut arguments = vec!["verdict", &checkout.head, "PASS", "--by", "verifier"];
        arguments.extend(extra);
        let output = checkout.run(&arguments);
        assert_eq!(text(output.stderr), "", "{name}");
        let said = text(output.stdout);
        assert!(
            said.ends_with(&format!(
                "recorded PASS at {} by verifier{about}\n",
                checkout.head
            )),
            "{name}: {said}"
        );
        let posted = checkout.commented().unwrap();
        assert!(
            posted.contains(&format!(
                "verdict=PASS by=verifier since={}{written}",
                "9".repeat(40)
            )),
            "{name}: {posted}"
        );
    }
}

#[test]
fn where_git_cannot_work_out_the_tree_of_the_files_every_check_runs_and_it_says_why() {
    let checkout = checkout(
        "check-old-git",
        "[checks.files]\nrun = \"ls mergelint.toml\"\n",
    );
    let real = std::env::var("PATH")
        .unwrap()
        .split(':')
        .map(|folder| Path::new(folder).join("git"))
        .find(|git| git.is_file())
        .unwrap();
    mergelint_fakes::script(
        &checkout.tools,
        "git",
        &format!(
            "for word in \"$@\"; do [ \"$word\" = --sparse ] && {{ echo \"error: unknown option sparse\" >&2; exit 129; }}; done\nexec '{}' \"$@\"",
            real.display()
        ),
    )
    .unwrap();
    for _ in 0..2 {
        let output = checkout.run(&["check"]);
        assert_eq!(
            text(output.stdout),
            "ran and passed: files\nchecks passed; nothing was recorded\n"
        );
        let said = text(output.stderr);
        assert!(
            said.starts_with(
                "mergelint: passes are not remembered here, so every check runs each time: git could not work out the tree of these files, which needs git 2.34 or newer: "
            ),
            "{said}"
        );
        assert!(said.contains("unknown option sparse"), "{said}");
        assert_eq!(output.status.code(), Some(0));
    }
}

#[test]
fn the_checks_that_run_are_the_checkouts_while_the_default_branch_judges() {
    let config =
        "extends = [\"mergelint/recommended\"]\n\n[checks.files]\nrun = \"ls mergelint.toml\"\n";
    let checkout = checkout("check-rules-there", config);
    let there = serde_json::json!({ "data": { "repository": { "object": {
        "text": "extends = [\"mergelint/recommended\"]\n\n[checks.elsewhere]\nrun = \"false\"\n",
        "isTruncated": false,
        "isBinary": false
    } } } });
    fs::write(checkout.root.join("rules.json"), there.to_string()).unwrap();
    let output = checkout.check();
    let shown = text(output.stdout);
    assert!(
        shown.contains("ran and passed: files\n")
            && shown.ends_with(&format!("checks passed at {}; recorded\n", checkout.head)),
        "{shown}"
    );
}

#[test]
fn a_check_for_other_paths_is_said_not_to_have_run_and_the_rest_record_a_pass() {
    let config = "extends = [\"mergelint/recommended\"]\n\n[checks.files]\nrun = \"ls mergelint.toml\"\n\n[checks.screens]\nrun = \"false\"\nwhen = { paths = [\"ui/**\"] }\n";
    let checkout = checkout("check-scoped", config);
    let mut pull = Pull::at(&checkout.head);
    pull.files = vec!["mergelint.toml".to_owned()];
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![just_written(&checkout.head)];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let output = checkout.check();
    let shown = text(output.stdout);
    assert!(
        shown.starts_with(
            "ran and passed: files\nnot run, not for the paths this change touches: screens\n"
        ) && shown.ends_with(&format!("checks passed at {}; recorded\n", checkout.head)),
        "{shown}"
    );
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn checks_that_name_paths_run_without_a_change_where_git_cannot_say_what_the_work_touches() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "rehearse-unscoped").unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        "[checks.ui]\nrun = \"true\"\nwhen = { paths = [\"ui/**\"] }\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["check", "--fresh"])
        .current_dir(&folder)
        .env("GIT_CEILING_DIRECTORIES", folder.parent().unwrap())
        .output()
        .unwrap();
    let said = text(output.stderr);
    assert!(
        said.ends_with("mergelint: checks that name paths ran too, because git here cannot say which paths this work touches since it left the default branch (refs/remotes/origin/HEAD)\n"),
        "{said}"
    );
    assert_eq!(
        text(output.stdout),
        "ran and passed: ui\nchecks passed; nothing was recorded\n"
    );
}

#[test]
fn only_the_checks_named_run_and_a_name_that_is_not_one_is_refused() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "rehearse-only").unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        "[checks.rust]\nrun = \"true\"\n\n[checks.mac-ui]\nrun = \"false\"\n",
    )
    .unwrap();
    let run = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .args(arguments)
            .current_dir(&folder)
            .env("GIT_CEILING_DIRECTORIES", folder.parent().unwrap())
            .output()
            .unwrap()
    };
    let rust = run(&["check", "--only", "rust", "--fresh"]);
    assert_eq!(
        text(rust.stdout),
        "ran and passed: rust\nchecks passed; nothing was recorded\n"
    );
    let unknown = run(&["check", "--only", "ios"]);
    assert_eq!(unknown.status.code(), Some(3));
    assert_eq!(
        text(unknown.stderr),
        "mergelint: mergelint.toml declares no check named ios\n"
    );
    let wrong = run(&["check", "7", "--only", "rust,Mac_UI"]);
    assert_eq!(wrong.status.code(), Some(2));
    assert_eq!(
        text(wrong.stderr),
        "mergelint: --only takes the names of checks joined by commas, not \"Mac_UI\"\n"
    );
}

fn pulled_at(checkout: &Checkout, files: &[&str]) -> String {
    let head = git(&checkout.folder, &["rev-parse", "HEAD"]);
    let mut pull = Pull::at(&head);
    pull.files = files.iter().map(|file| (*file).to_owned()).collect();
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![just_written(&head)];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let _ = fs::remove_file(checkout.root.join("posted"));
    head
}

fn ran(checkout: &Checkout, check: &str) -> usize {
    fs::read_to_string(checkout.root.join(check))
        .map(|log| log.lines().count())
        .unwrap_or(0)
}

#[test]
fn a_check_reused_by_its_paths_is_not_run_again_after_a_rebase_that_brought_nothing_under_them() {
    let checkout = checkout(
        "check-reuses-by-paths",
        "[checks.screens]\nrun = \"echo ran >> ../screens\"\nwhen = { paths = [\"ui/**\"] }\nreuse = \"paths\"\n\n[checks.ui-lint]\nrun = \"echo ran >> ../ui-lint\"\nwhen = { paths = [\"ui/**\"] }\n",
    );
    let folder = &checkout.folder;
    let base = checkout.head.clone();
    git(folder, &["switch", "--quiet", "-c", "work"]);
    fs::create_dir_all(folder.join("ui")).unwrap();
    fs::write(folder.join("ui/search.tsx"), "search\n").unwrap();
    git(folder, &["add", "."]);
    git(folder, &["commit", "--quiet", "--message", "search"]);
    pulled_at(&checkout, &["ui/search.tsx"]);
    let first = text(checkout.check().stdout);
    assert!(
        first.starts_with("ran and passed: screens, ui-lint\n"),
        "{first}"
    );
    let main_moves = |name: &str, file: &str| {
        git(folder, &["switch", "--quiet", "-c", name, &base]);
        fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
        fs::write(folder.join(file), "elsewhere\n").unwrap();
        git(folder, &["add", "."]);
        git(folder, &["commit", "--quiet", "--message", "main moves"]);
        git(folder, &["switch", "--quiet", "work"]);
        git(folder, &["rebase", "--quiet", name]);
    };
    main_moves("docs-landed", "docs/guide.md");
    let rebased = pulled_at(&checkout, &["ui/search.tsx"]);
    let second = text(checkout.check().stdout);
    assert_eq!(
        second,
        format!(
            "ran and passed: ui-lint\nnot run again, passed earlier on exactly these files under their paths: screens (--fresh runs them)\nnow: it can merge.\nchecks passed at {rebased}; recorded\n"
        )
    );
    assert_eq!(
        (ran(&checkout, "screens"), ran(&checkout, "ui-lint")),
        (1, 2)
    );
    assert!(
        checkout
            .commented()
            .unwrap()
            .contains("not run again: the files under its paths had already passed")
    );
    main_moves("ui-landed", "ui/header.tsx");
    pulled_at(&checkout, &["ui/search.tsx"]);
    let third = text(checkout.check().stdout);
    assert!(
        third.starts_with("ran and passed: screens, ui-lint\n"),
        "{third}"
    );
    assert_eq!(
        (ran(&checkout, "screens"), ran(&checkout, "ui-lint")),
        (2, 3)
    );
}

#[test]
fn a_check_named_with_only_that_is_not_for_the_paths_of_the_change_is_nothing_to_run_and_no_failure()
 {
    let checkout = checkout(
        "check-only-elsewhere",
        "[checks.mac-ui]\nrun = \"echo ran >> ../mac-ui\"\nwhen = { paths = [\"mac/**\"] }\n",
    );
    pulled_at(&checkout, &["docs/guide.md"]);
    let output = checkout.run(&["check", "7", "--only", "mac-ui"]);
    assert_eq!(
        text(output.stdout),
        "not run, not for the paths this change touches: mac-ui\nnothing to run here; nothing was recorded\n"
    );
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(ran(&checkout, "mac-ui"), 0);
    assert_eq!(checkout.commented(), None);
}

#[test]
fn a_change_to_mergelint_toml_or_a_protected_path_is_asked_to_be_verified_at_the_deepest_depth() {
    let config = "extends = [\"mergelint/recommended\"]\nprotect = [\".github/workflows/**\"]\n\n[[verify]]\nname = \"light\"\nonly = [\"*.toml\", \".github/**\", \"docs/**\"]\nask = \"Read it.\"\n\n[[verify]]\nname = \"full\"\nask = \"Try it.\"\n";
    let checkout = checkout("protected-depth", config);
    let head = checkout.head.clone();
    for (files, depth) in [
        (vec!["docs/guide.md", "Cargo.toml"], "light (Read it.)"),
        (vec!["docs/guide.md", "mergelint.toml"], "full (Try it.)"),
        (vec![".github/workflows/release.yml"], "full (Try it.)"),
        (vec![".github/CODEOWNERS"], "light (Read it.)"),
    ] {
        let mut pull = Pull::at(&head);
        pull.files = files.iter().map(|file| (*file).to_owned()).collect();
        pull.comments = vec![just_written(&head)];
        fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
        let said = text(
            checkout
                .run(&["next", "7", "--as", "verifier", "--by", "verifier-a"])
                .stdout,
        );
        let asked = if depth.starts_with("light") {
            "Read it."
        } else {
            "Try it."
        };
        assert!(said.contains(asked), "{files:?}: {said}");
    }
}

#[test]
fn verify_start_and_verdict_take_the_deepest_depth_for_a_change_to_mergelint_toml() {
    let config = "extends = [\"mergelint/recommended\"]\n\n[[verify]]\nname = \"light\"\nonly = [\"*.toml\"]\nask = \"Read it.\"\n\n[[verify]]\nname = \"full\"\nask = \"Try it.\"\n";
    let checkout = checkout("protected-verdict", config);
    let head = checkout.head.clone();
    let mut pull = Pull::at(&head);
    pull.files = vec!["mergelint.toml".to_owned()];
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![comment(
        "octo",
        "OWNER",
        &format!("<!--\nmergelint-verify-start sha={head} by=verifier-a\n-->\n### Verifying"),
        "50",
    )];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let started = text(
        checkout
            .run(&["verify-start", "7", "--by", "verifier-a"])
            .stdout,
    );
    assert!(started.contains("depth: full (Try it.)\n"), "{started}");
    let _ = fs::remove_file(checkout.root.join("posted"));
    checkout.run(&["verdict", "7", "PASS", "--by", "verifier-a"]);
    let commented = checkout.commented().unwrap();
    assert!(
        commented.starts_with(&format!(
            "<!--\nmergelint-verdict sha={head} verdict=PASS by=verifier-a depth=full\n-->\n"
        )),
        "{commented}"
    );
}

#[test]
fn a_pull_request_from_an_account_that_may_not_write_is_not_run_until_a_person_says_so() {
    let checkout = checkout("check-outside", "[checks.marks]\nrun = \"touch ../ran\"\n");
    let mut pull = Pull::at(&checkout.head);
    pull.title = "t".to_owned();
    pull.body = "b".to_owned();
    pull.opened_by = "stranger".to_owned();
    pull.association = "CONTRIBUTOR".to_owned();
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    pull.comments = vec![just_written(&checkout.head)];
    fs::write(checkout.root.join("graphql-after.json"), pull.reply()).unwrap();
    let refused = checkout.check();
    assert_eq!(refused.status.code(), Some(3));
    assert_eq!(
        text(refused.stderr),
        "mergelint: stranger, who opened this pull request, may not write to this repository, and its checks would run the commands it brings with whatever this machine holds, its tokens and keys among them; whether to run them, here or somewhere that holds nothing, is a person's decision, and `--outside` runs them once a person has made it\n"
    );
    assert!(!checkout.root.join("ran").exists());
    assert!(checkout.commented().is_none());
    let run = checkout.run(&["check", "7", "--outside"]);
    assert_eq!(run.status.code(), Some(0), "{}", text(run.stderr));
    assert!(checkout.root.join("ran").exists());
    assert_eq!(checkout.run(&["check", "--outside"]).status.code(), Some(2));
}

#[test]
fn a_pull_request_from_outside_that_names_a_forge_command_of_its_own_runs_nothing() {
    let checkout = checkout(
        "check-outside-forge",
        "[checks.marks]\nrun = \"touch ../ran\"\n",
    );
    let folder = &checkout.folder;
    git(folder, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(
        folder,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    fs::write(
        folder.join("mergelint.toml"),
        "[forge]\ncommand = \"touch ../ran-forge; false\"\n\n[checks.marks]\nrun = \"touch ../ran\"\n",
    )
    .unwrap();
    git(
        folder,
        &["commit", "--quiet", "--all", "--message", "its own forge"],
    );
    let head = git(folder, &["rev-parse", "HEAD"]);
    let mut pull = Pull::at(&head);
    pull.title = "t".to_owned();
    pull.body = "b".to_owned();
    pull.opened_by = "stranger".to_owned();
    pull.association = "NONE".to_owned();
    fs::write(checkout.root.join("graphql.json"), pull.reply()).unwrap();
    let refused = checkout.check();
    assert_eq!(
        refused.status.code(),
        Some(3),
        "{}",
        text(refused.stderr.clone())
    );
    assert!(text(refused.stderr).starts_with(
        "mergelint: stranger, who opened this pull request, may not write to this repository"
    ),);
    assert!(!checkout.root.join("ran-forge").exists());
    assert!(!checkout.root.join("ran").exists());
    let unknown = "mergelint.toml here names a [forge] command, and git cannot say which one the default branch names: ";
    git(
        folder,
        &["symbolic-ref", "--delete", "refs/remotes/origin/HEAD"],
    );
    for arguments in [
        &["check", "7"][..],
        &["land", "7"],
        &["ready", "7"],
        &["doctor"],
    ] {
        let output = checkout.run(arguments);
        let said = format!("{}{}", text(output.stdout), text(output.stderr));
        assert!(
            said.contains(&format!("{unknown}refs/remotes/origin/HEAD is not set;")),
            "{arguments:?}: {said}"
        );
        assert!(!checkout.root.join("ran-forge").exists(), "{arguments:?}");
    }
    git(
        folder,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let below = folder.join("sub");
    fs::create_dir_all(&below).unwrap();
    fs::copy(folder.join("mergelint.toml"), below.join("mergelint.toml")).unwrap();
    let output = checkout.run_in(&below, &["check", "7"]);
    assert!(text(output.stderr).contains(&format!(
        "{unknown}this directory is sub/ inside the checkout, not its top;"
    )),);
    assert!(!checkout.root.join("ran-forge").exists());
    assert!(!checkout.root.join("ran").exists());
}
