#![cfg(unix)]

use mergelint_adapter_github::Github;
use mergelint_model::{Actor, Outcome, RecordKind, Verdict};
use mergelint_ports::{ChangeSource, MergedSource, RecordWriter};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn stand_in(name: &str, script: &str) -> String {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&folder).unwrap();
    let program = folder.join("gh");
    fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    program.to_string_lossy().into_owned()
}

fn printing(name: &str, pull: &Value) -> String {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&folder).unwrap();
    let reply = folder.join("pull.json");
    fs::write(&reply, pull.to_string()).unwrap();
    let asked = folder.join("asked");
    stand_in(
        name,
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\n/bin/cat '{}'",
            asked.display(),
            reply.display()
        ),
    )
}

fn pull(comments: Value) -> Value {
    json!({
        "headRefOid": "b".repeat(40),
        "author": { "login": "octo", "is_bot": false },
        "title": "fix(list): stop the flicker",
        "body": "## Why\nIt flickered.\n",
        "comments": comments,
        "files": [{ "path": "src/list.rs" }, { "path": "db/migrations/001.sql" }],
        "changedFiles": 2,
        "statusCheckRollup": []
    })
}

#[test]
fn a_pull_request_becomes_a_change_with_the_records_in_its_comments() {
    let sha = "b".repeat(40);
    let program = printing(
        "reads",
        &pull(json!([
            { "author": { "login": "octo" }, "authorAssociation": "MEMBER", "body": "Ready." },
            { "author": { "login": "octo" }, "authorAssociation": "MEMBER", "body": format!("mergelint-submit sha={sha} by=worker") },
            { "author": { "login": "hubot" }, "authorAssociation": "MEMBER", "body": format!("mergelint-verdict sha={sha} verdict=PASS\n\nWatched it.") }
        ])),
    );
    let change = Github::new(&program, "mergelint", &[]).change("7").unwrap();
    assert_eq!(change.head.as_str(), sha);
    assert_eq!(change.author, Actor::Agent("worker".to_owned()));
    assert_eq!(change.title, "fix(list): stop the flicker");
    assert_eq!(change.body, "## Why\nIt flickered.\n");
    assert_eq!(change.paths, ["src/list.rs", "db/migrations/001.sql"]);
    assert_eq!(change.records.len(), 2);
    assert_eq!(change.records[1].kind, RecordKind::Verdict(Verdict::Pass));
    assert_eq!(change.records[1].by, Actor::Person("hubot".to_owned()));
    let asked = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("reads/asked");
    assert_eq!(
        fs::read_to_string(asked).unwrap(),
        "pr\nview\n--json\nheadRefOid,author,title,body,comments,files,changedFiles,statusCheckRollup\n--\n7\n"
    );
}

#[test]
fn only_those_who_can_write_to_the_repository_or_are_named_may_record() {
    let sha = "b".repeat(40);
    let pass = format!("mergelint-verdict sha={sha} verdict=PASS");
    let comment = |login: &str, association: Value| json!({ "author": { "login": login }, "authorAssociation": association, "body": pass });
    let comments = json!([
        comment("owner", json!("OWNER")),
        comment("member", json!("MEMBER")),
        comment("collaborator", json!("COLLABORATOR")),
        comment("contributor", json!("CONTRIBUTOR")),
        comment("passerby", json!("NONE")),
        comment("unknown", Value::Null),
        comment("our-bot", json!("NONE"))
    ]);
    let program = printing("writers", &pull(comments));
    let github = Github::new(&program, "mergelint", &["our-bot".to_owned()]);
    let change = github.change("7").unwrap();
    let recorded: Vec<String> = change
        .records
        .iter()
        .map(|record| record.by.to_string())
        .collect();
    assert_eq!(recorded, ["owner", "member", "collaborator", "our-bot"]);
    assert_eq!(change.rejected.len(), 3);
}

#[test]
fn a_bot_that_opened_the_pull_request_is_an_agent() {
    let mut opened_by_bot = pull(json!([]));
    opened_by_bot["author"] = json!({ "login": "app/worker", "is_bot": true });
    let program = printing("bot", &opened_by_bot);
    let change = Github::new(&program, "mergelint", &[]).change("7").unwrap();
    assert_eq!(change.author, Actor::Agent("app/worker".to_owned()));
}

#[test]
fn records_with_another_prefix_are_not_this_repositorys() {
    let sha = "b".repeat(40);
    let comments = json!([
        { "author": { "login": "hubot" }, "authorAssociation": "MEMBER", "body": format!("mergelint-verdict sha={sha} verdict=PASS") },
        { "author": { "login": "hubot" }, "authorAssociation": "MEMBER", "body": format!("acme-verdict sha={sha} verdict=FAIL") }
    ]);
    let program = printing("prefix", &pull(comments));
    let change = Github::new(&program, "acme", &[]).change("7").unwrap();
    assert_eq!(change.records.len(), 1);
    assert_eq!(change.records[0].kind, RecordKind::Verdict(Verdict::Fail));
}

#[test]
fn what_the_cli_says_when_it_fails_is_passed_on() {
    let program = stand_in("fails", "echo 'no pull requests found' >&2\nexit 1");
    let error = Github::new(&program, "mergelint", &[])
        .change("7")
        .unwrap_err();
    assert_eq!(
        error.0,
        "the pull request 7 could not be read: no pull requests found"
    );
}

#[test]
fn a_cli_that_is_not_installed_is_named() {
    let error = Github::new("/nonexistent/gh", "mergelint", &[])
        .change("7")
        .unwrap_err();
    assert!(
        error
            .0
            .starts_with("the GitHub CLI (/nonexistent/gh) did not start"),
        "{error}"
    );
}

#[test]
fn a_reply_without_a_head_is_an_error() {
    let mut headless = pull(json!([]));
    headless["headRefOid"] = Value::Null;
    let program = printing("headless", &headless);
    let error = Github::new(&program, "mergelint", &[])
        .change("7")
        .unwrap_err();
    assert_eq!(error.0, "the GitHub CLI gave no headRefOid");
}

#[test]
fn a_pull_request_whose_files_are_only_partly_listed_is_an_error() {
    let mut partial = pull(json!([]));
    partial["changedFiles"] = json!(250);
    let program = printing("partial", &partial);
    let error = Github::new(&program, "mergelint", &[])
        .change("7")
        .unwrap_err();
    assert_eq!(
        error.0,
        "the pull request 7 changes 250 files and the GitHub CLI listed 2; it cannot be judged from part of its files"
    );
}

#[test]
fn the_ci_checks_of_the_head_come_with_their_outcomes() {
    let mut checked = pull(json!([]));
    checked["statusCheckRollup"] = json!([
        { "__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS" },
        { "__typename": "CheckRun", "name": "docs", "status": "COMPLETED", "conclusion": "SKIPPED" },
        { "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "FAILURE" },
        { "__typename": "CheckRun", "name": "slow", "status": "COMPLETED", "conclusion": "TIMED_OUT" },
        { "__typename": "CheckRun", "name": "lint", "status": "IN_PROGRESS", "conclusion": "" },
        { "__typename": "StatusContext", "context": "deploy/preview", "state": "SUCCESS" },
        { "__typename": "StatusContext", "context": "license", "state": "PENDING" },
        { "__typename": "StatusContext", "context": "coverage", "state": "ERROR" },
        { "__typename": "Novel", "name": "new-kind" }
    ]);
    let program = printing("ci", &checked);
    let change = Github::new(&program, "mergelint", &[]).change("7").unwrap();
    let outcomes: Vec<(&str, Outcome)> = change
        .ci
        .iter()
        .map(|check| (check.name.as_str(), check.outcome))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("build", Outcome::Passed),
            ("docs", Outcome::Passed),
            ("test", Outcome::Failed),
            ("slow", Outcome::Failed),
            ("lint", Outcome::Pending),
            ("deploy/preview", Outcome::Passed),
            ("license", Outcome::Pending),
            ("coverage", Outcome::Failed),
            ("new-kind", Outcome::Failed),
        ]
    );
}

#[test]
fn a_record_is_written_as_a_comment_on_the_pull_request() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("writes");
    let asked = folder.join("asked");
    let program = stand_in(
        "writes",
        &format!("printf '%s\\n' \"$@\" > '{}'", asked.display()),
    );
    let github = Github::new(&program, "mergelint", &[]);
    github
        .write("7", "mergelint-checks sha=abc result=pass")
        .unwrap();
    assert_eq!(
        fs::read_to_string(asked).unwrap(),
        "pr\ncomment\n--body\nmergelint-checks sha=abc result=pass\n--\n7\n"
    );
}

#[test]
fn a_record_that_could_not_be_written_is_an_error() {
    let program = stand_in("refuses", "echo 'not permitted' >&2\nexit 1");
    let error = Github::new(&program, "mergelint", &[])
        .write("7", "mergelint-checks sha=abc result=pass")
        .unwrap_err();
    assert_eq!(
        error.0,
        "the record could not be written to the pull request 7: not permitted"
    );
}

#[test]
fn merged_pull_requests_are_listed_and_each_is_read_on_its_own() {
    let sha = "b".repeat(40);
    let mut first = pull(json!([
        { "author": { "login": "hubot" }, "authorAssociation": "MEMBER", "body": format!("mergelint-verdict sha={sha} verdict=PASS") }
    ]));
    first["number"] = json!(12);
    let mut partial = pull(json!([]));
    partial["number"] = json!(11);
    partial["title"] = json!("chore: move everything");
    partial["changedFiles"] = json!(900);
    let program = printing("merged", &json!([first, partial]));
    let merged = Github::new(&program, "mergelint", &[]).merged(25).unwrap();
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].reference, "#12");
    assert_eq!(merged[0].title, "fix(list): stop the flicker");
    assert_eq!(merged[0].change.as_ref().unwrap().records.len(), 1);
    assert_eq!(merged[1].reference, "#11");
    assert!(
        merged[1]
            .change
            .as_ref()
            .unwrap_err()
            .0
            .starts_with("the pull request #11 changes 900 files")
    );
    let asked = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("merged/asked");
    assert_eq!(
        fs::read_to_string(asked).unwrap(),
        "pr\nlist\n--state\nmerged\n--limit\n25\n--json\nnumber,headRefOid,author,title,body,comments,files,changedFiles,statusCheckRollup\n"
    );
}
