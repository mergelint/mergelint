#![cfg(unix)]

use mergelint_adapter_github::Github;
use mergelint_fakes::github::{Commit, Pull, comment, commit_files, compared};
use mergelint_fakes::{fresh_folder, github_cli, script};
use mergelint_model::RecordKind;
use mergelint_ports::{ChangeSource, RecordWriter};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn head() -> String {
    "b".repeat(40)
}

struct Stand {
    folder: PathBuf,
    program: String,
}

fn stand(name: &str) -> Stand {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let program = github_cli(&folder.join("tools"), &folder).unwrap();
    Stand {
        program: program.to_string_lossy().into_owned(),
        folder,
    }
}

impl Stand {
    fn replies(&self, graphql: &str, rest: &str) {
        fs::write(self.folder.join("graphql.json"), graphql).unwrap();
        fs::write(self.folder.join("rest.json"), rest).unwrap();
    }

    fn github(&self, hostname: Option<&str>) -> Github {
        Github::with_cli(
            &self.program,
            hostname,
            Some("acme/widgets"),
            "mergelint",
            &[],
        )
        .unwrap()
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.folder.join(file)).unwrap()
    }
}

#[test]
fn a_pull_request_is_read_by_handing_the_query_to_the_github_cli() {
    let stand = stand("cli-reads");
    let mut pull = Pull::at(&head());
    pull.comments = vec![comment(
        "hubot",
        "MEMBER",
        &format!("mergelint-checks sha={} result=pass", head()),
        "10",
    )];
    stand.replies(&pull.reply(), "{}");
    let change = stand.github(None).change("7").unwrap();
    assert_eq!(change.records[0].kind, RecordKind::Checks { passed: true });
    assert_eq!(stand.read("asked"), "api\ngraphql\n--input\n-\n");
}

#[test]
fn another_host_is_named_to_the_github_cli() {
    let stand = stand("cli-host");
    stand.replies(&Pull::at(&head()).reply(), "{}");
    stand.github(Some("git.example.com")).change("7").unwrap();
    assert_eq!(
        stand.read("asked"),
        "api\ngraphql\n--input\n-\n--hostname\ngit.example.com\n"
    );
}

#[test]
fn a_commit_is_read_with_a_query_a_comparison_and_a_listing_of_its_files() {
    let stand = stand("cli-commit");
    stand.replies(
        &Commit::at(&head()).reply(),
        &commit_files(&["src/list.rs"]),
    );
    fs::write(
        stand.folder.join("compare.json"),
        compared(1, &"a".repeat(40), &["src/list.rs"]),
    )
    .unwrap();
    let change = stand.github(None).change(&head()).unwrap();
    assert_eq!(change.paths, ["src/list.rs"]);
    assert_eq!(
        stand.read("asked"),
        format!(
            "api\ngraphql\n--input\n-\napi\nrepos/acme/widgets/compare/main...{head}?per_page=1&page=1\napi\nrepos/acme/widgets/commits/{head}?per_page=100&page=1\n",
            head = head()
        )
    );
}

#[test]
fn a_record_is_posted_through_the_github_cli_with_its_text_on_standard_input() {
    let stand = stand("cli-writes");
    stand.replies("{}", "{}");
    let written = stand
        .github(None)
        .write("7", "the comment\nin full")
        .unwrap();
    assert_eq!(written.as_deref(), Some("41"));
    assert_eq!(
        stand.read("posted-to"),
        "api\nrepos/acme/widgets/issues/7/comments\n--method\nPOST\n--input\n-\n"
    );
    let posted: Value = serde_json::from_str(&stand.read("posted")).unwrap();
    assert_eq!(posted, json!({ "body": "the comment\nin full" }));
}

fn failing(name: &str, body: &str) -> Github {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let program = script(&folder, "gh", body).unwrap();
    Github::with_cli(
        &program.to_string_lossy(),
        None,
        Some("acme/widgets"),
        "mergelint",
        &[],
    )
    .unwrap()
}

#[test]
fn what_the_github_cli_says_when_it_fails_is_passed_on() {
    let github = failing(
        "cli-fails",
        "/bin/cat > /dev/null\necho 'gh: Not Found (HTTP 404)' >&2\nexit 1",
    );
    assert_eq!(
        github.change("7").unwrap_err().0,
        "GitHub did not accept the request: Not Found (HTTP 404)"
    );
}

#[test]
fn a_query_github_refuses_is_reported_the_same_way_as_without_the_cli() {
    let github = failing(
        "cli-refused",
        "/bin/cat > /dev/null\necho '{\"data\":{\"repository\":null},\"errors\":[{\"message\":\"Could not resolve to a Repository\"}]}'\necho 'gh: Could not resolve to a Repository' >&2\nexit 1",
    );
    assert_eq!(
        github.change("7").unwrap_err().0,
        "GitHub refused the query: Could not resolve to a Repository"
    );
}

#[test]
fn a_github_cli_that_is_not_installed_is_named_with_what_to_do_instead() {
    let github = Github::with_cli(
        "/nonexistent/gh",
        None,
        Some("acme/widgets"),
        "mergelint",
        &[],
    )
    .unwrap();
    let error = github.change("7").unwrap_err().0;
    assert!(
        error.starts_with("the GitHub CLI (/nonexistent/gh) did not start"),
        "{error}"
    );
    assert!(error.contains("GITHUB_TOKEN or GH_TOKEN"), "{error}");
}

#[test]
fn a_github_cli_that_does_not_read_its_input_is_still_heard() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "cli-deaf").unwrap();
    fs::write(folder.join("reply.json"), Pull::at(&head()).reply()).unwrap();
    let program = script(
        &folder,
        "gh",
        &format!("/bin/cat '{}'", folder.join("reply.json").display()),
    )
    .unwrap();
    let github = Github::with_cli(
        &program.to_string_lossy(),
        None,
        Some("acme/widgets"),
        "mergelint",
        &[],
    )
    .unwrap();
    assert_eq!(github.change("7").unwrap().head.as_str(), head());
}

#[test]
fn a_comment_is_amended_through_the_github_cli() {
    let stand = stand("cli-amends");
    stand.replies("{}", "{}");
    stand.github(None).amend("7", "41", "again").unwrap();
    assert_eq!(
        stand.read("patched-to"),
        "api\nrepos/acme/widgets/issues/comments/41\n--method\nPATCH\n--input\n-\n"
    );
    let patched: Value = serde_json::from_str(&stand.read("patched")).unwrap();
    assert_eq!(patched, json!({ "body": "again" }));
}

#[test]
fn a_write_github_rejects_through_the_cli_is_an_error_and_never_reported_as_written() {
    let github = failing(
        "cli-rejected",
        "/bin/cat > /dev/null\necho '{\"message\":\"Validation Failed\",\"errors\":[{\"resource\":\"CommitComment\",\"code\":\"custom\",\"field\":\"body\"}]}'\necho 'gh: Validation Failed (HTTP 422)' >&2\nexit 1",
    );
    assert_eq!(
        github.write("7", "too long").unwrap_err().0,
        "GitHub did not accept the request: Validation Failed (HTTP 422)"
    );
    assert!(github.amend("7", "41", "too long").is_err());
}
