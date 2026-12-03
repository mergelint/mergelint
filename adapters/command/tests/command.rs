#![cfg(unix)]

use mergelint_adapter_command::CommandForge;
use mergelint_model::{Actor, Moment, Outcome, RecordKind, Sha, Verdict};
use mergelint_ports::{ChangeSource, Lander, MergedSource, RecordWriter, RulesSource};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn script(name: &str, body: &str) -> String {
    mergelint_fakes::script(&folder(name), "forge", body)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn printing(name: &str, reply: &Value) -> String {
    let folder = folder(name);
    fs::write(folder.join("reply.json"), reply.to_string()).unwrap();
    script(
        name,
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\n/bin/cat '{}'",
            folder.join("asked").display(),
            folder.join("reply.json").display()
        ),
    )
}

fn pull(comments: Value) -> Value {
    json!({
        "head": "b".repeat(40),
        "opened_by": { "name": "octo", "agent": false },
        "title": "fix(list): stop the flicker",
        "body": "## Why\nIt flickered.\n",
        "paths": ["src/list.rs"],
        "ci": [
            { "name": "build", "outcome": "passed" },
            { "name": "test", "outcome": "pending" },
            { "name": "lint", "outcome": "exploded" }
        ],
        "comments": comments
    })
}

fn forge(command: &str) -> CommandForge {
    CommandForge::new(command, "mergelint", &["our-bot".to_owned()])
}

#[test]
fn the_command_is_asked_for_a_change_and_its_json_becomes_one() {
    let sha = "b".repeat(40);
    let pass = format!("mergelint-verdict sha={sha} verdict=PASS");
    let command = printing(
        "reads",
        &pull(json!([
            { "writer": "hubot", "may_record": true, "text": pass },
            { "writer": "passerby", "may_record": false, "text": pass },
            { "writer": "our-bot", "may_record": false, "text": format!("mergelint-checks sha={sha} result=pass") },
            { "writer": "silent", "text": pass }
        ])),
    );
    let change = forge(&command).change("42").unwrap();
    assert_eq!(change.head.as_str(), sha);
    assert_eq!(change.author, Actor::Person("octo".to_owned()));
    assert_eq!(change.paths, ["src/list.rs"]);
    let outcomes: Vec<Outcome> = change.ci.iter().map(|check| check.outcome).collect();
    assert_eq!(
        outcomes,
        [Outcome::Passed, Outcome::Pending, Outcome::Failed]
    );
    let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
    assert_eq!(
        kinds,
        [
            &RecordKind::Verdict(Verdict::Pass),
            &RecordKind::Checks { passed: true }
        ]
    );
    assert_eq!(change.rejected.len(), 2);
    assert_eq!(
        fs::read_to_string(folder("reads").join("asked")).unwrap(),
        "change\n42\n"
    );
}

#[test]
fn a_command_with_arguments_of_its_own_gets_ours_after_them() {
    let command = printing("arguments", &pull(json!([])));
    forge(&format!("{command} --host example.test"))
        .change("42")
        .unwrap();
    assert_eq!(
        fs::read_to_string(folder("arguments").join("asked")).unwrap(),
        "--host\nexample.test\nchange\n42\n"
    );
}

#[test]
fn merged_changes_are_listed_and_one_the_command_could_not_read_is_kept() {
    let command = printing(
        "merged",
        &json!([
            { "reference": "!9", "change": pull(json!([])), "landed_as": "c".repeat(40), "landed_ci": "failed" },
            { "reference": "!8", "error": "too large to read" },
            { "reference": "!7", "change": pull(json!([])), "landed_ci": "passed" },
            { "reference": "!6", "change": pull(json!([])), "landed_ci": "pending" }
        ]),
    );
    let merged = forge(&command).merged(4).unwrap();
    assert_eq!(merged[0].reference, "!9");
    assert_eq!(merged[0].title, "fix(list): stop the flicker");
    assert_eq!(
        (
            merged[0]
                .landed_as
                .as_ref()
                .map(|sha| sha.as_str().to_owned()),
            merged[0].landed_ci
        ),
        (Some("c".repeat(40)), Some(mergelint_model::Outcome::Failed))
    );
    assert_eq!(
        (merged[1].landed_as.clone(), merged[1].landed_ci),
        (None, None)
    );
    assert_eq!(
        (merged[2].landed_ci, merged[3].landed_ci),
        (
            Some(mergelint_model::Outcome::Passed),
            Some(mergelint_model::Outcome::Pending)
        )
    );
    assert!(merged[0].change.is_ok());
    assert_eq!(merged[1].reference, "!8");
    assert_eq!(
        merged[1].change.as_ref().unwrap_err().0,
        "too large to read"
    );
    assert_eq!(
        fs::read_to_string(folder("merged").join("asked")).unwrap(),
        "merged\n4\n"
    );
}

#[test]
fn a_record_is_handed_to_the_command_on_its_input() {
    let folder = folder("records");
    let command = script(
        "records",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'\n/bin/cat > '{}'",
            folder.join("asked").display(),
            folder.join("given").display()
        ),
    );
    forge(&command)
        .write("42", "mergelint-checks sha=abc result=fail\n\nFailed: test")
        .unwrap();
    assert_eq!(
        fs::read_to_string(folder.join("asked")).unwrap(),
        "record\n42\n"
    );
    assert_eq!(
        fs::read_to_string(folder.join("given")).unwrap(),
        "mergelint-checks sha=abc result=fail\n\nFailed: test"
    );
}

#[test]
fn what_the_command_says_when_it_fails_is_passed_on() {
    let command = script("fails", "echo 'no such merge request' >&2\nexit 4");
    let error = forge(&command).change("42").unwrap_err();
    assert_eq!(
        error.0,
        format!("the forge command ({command} change 42) failed: no such merge request")
    );
}

#[test]
fn a_reply_that_leaves_something_out_is_an_error_that_names_it() {
    for field in ["head", "title", "body", "paths", "ci", "comments"] {
        let mut partial = pull(json!([]));
        partial.as_object_mut().unwrap().remove(field);
        let command = printing(&format!("without-{field}"), &partial);
        let error = forge(&command).change("42").unwrap_err();
        assert_eq!(error.0, format!("the forge command gave no {field}"));
    }
}

#[test]
fn the_command_is_asked_to_land_a_change_at_one_commit_and_says_what_it_landed_as() {
    let head = Sha::parse(&"b".repeat(40)).unwrap();
    let merged = "e".repeat(40);
    let asked = folder("land").join("asked");
    let lands = script(
        "land",
        &format!(
            "printf '%s ' \"$@\" > '{}'\necho '{{\"landed_as\":\"{merged}\"}}'",
            asked.display()
        ),
    );
    assert_eq!(
        forge(&lands)
            .land(
                "!42",
                &head,
                &mergelint_ports::Merging {
                    method: Some("squash"),
                    ..mergelint_ports::Merging::default()
                }
            )
            .unwrap()
            .as_str(),
        merged
    );
    assert_eq!(
        fs::read_to_string(&asked).unwrap(),
        format!("land !42 {head} squash ")
    );
    forge(&lands)
        .land("!42", &head, &mergelint_ports::Merging::default())
        .unwrap();
    assert_eq!(
        fs::read_to_string(&asked).unwrap(),
        format!("land !42 {head} ")
    );
    for silent in ["true", "echo '{}'", "echo landed"] {
        let name = format!("land-silent-{}", silent.len());
        assert_eq!(
            forge(&script(&name, silent))
                .land("!42", &head, &mergelint_ports::Merging::default())
                .unwrap_err()
                .0,
            "the forge command did not say which commit the change landed as; it may be landed all the same, and nothing was recorded on it"
        );
    }
    let refuses = script("land-refused", "echo 'the head moved' >&2; exit 1");
    let refused = forge(&refuses)
        .land("!42", &head, &mergelint_ports::Merging::default())
        .unwrap_err()
        .0;
    assert!(refused.contains("the head moved"), "{refused}");
    assert!(!refused.contains("may be landed"), "{refused}");
}

#[test]
fn the_command_says_what_mergelint_toml_the_default_branch_has_or_that_it_has_none() {
    let rules = |name: &str, reply: Value| forge(&printing(name, &reply)).rules();
    assert_eq!(
        rules("rules-text", json!({ "text": "extends = []\n" }))
            .unwrap()
            .as_deref(),
        Some("extends = []\n")
    );
    assert_eq!(
        fs::read_to_string(folder("rules-text").join("asked")).unwrap(),
        "rules\n"
    );
    assert_eq!(rules("rules-none", json!({ "text": null })).unwrap(), None);
    assert!(
        rules("rules-silent", json!({}))
            .unwrap_err()
            .0
            .contains("has no text")
    );
}

#[test]
fn a_comment_may_give_its_id_and_its_records_name_it() {
    let sha = "b".repeat(40);
    let pass = format!("mergelint-verdict sha={sha} verdict=PASS");
    let change = forge(&printing(
        "ids",
        &pull(json!([
            { "writer": "hubot", "may_record": true, "text": pass, "id": "IC_kwDO42" },
            { "writer": "hubot", "may_record": true, "text": pass, "id": 1234567 },
            { "writer": "hubot", "may_record": true, "text": pass }
        ])),
    ))
    .change("42")
    .unwrap();
    let ids: Vec<Option<&str>> = change
        .records
        .iter()
        .map(|record| record.comment.as_deref())
        .collect();
    assert_eq!(ids, [Some("IC_kwDO42"), Some("1234567"), None]);
    for (at, wrong) in [
        json!(-1),
        json!(1.5),
        json!(["IC_kwDO42"]),
        json!(""),
        json!(" "),
    ]
    .into_iter()
    .enumerate()
    {
        let refused = forge(&printing(
            &format!("id-wrong-{at}"),
            &pull(json!([{ "writer": "hubot", "may_record": true, "text": pass, "id": wrong }])),
        ))
        .change("42")
        .unwrap_err();
        assert_eq!(
            refused.0, "a comment's id is neither text with something in it nor a whole number",
            "{wrong}"
        );
    }
}

#[test]
fn a_comment_may_say_when_it_was_written_and_its_records_keep_that() {
    let sha = "b".repeat(40);
    let pass = format!("mergelint-verdict sha={sha} verdict=PASS");
    let change = forge(&printing(
        "written",
        &pull(json!([
            { "writer": "hubot", "may_record": true, "text": pass, "written": "2026-11-27T10:05:00Z" },
            { "writer": "hubot", "may_record": true, "text": pass }
        ])),
    ))
    .change("42")
    .unwrap();
    let written: Vec<Option<Moment>> = change.records.iter().map(|record| record.written).collect();
    assert_eq!(written, [Moment::parse("2026-11-27T10:05:00Z").ok(), None]);
    let refused = forge(&printing(
        "written-wrong",
        &pull(json!([{ "writer": "hubot", "may_record": true, "text": pass, "written": "yesterday" }])),
    ))
    .change("42")
    .unwrap_err();
    assert_eq!(
        refused.0,
        "a comment's written: \"yesterday\" is not a time such as 2026-11-27T04:15:25Z"
    );
}

#[test]
fn a_merged_change_may_say_when_it_was_merged_and_one_that_says_it_wrongly_is_not_read() {
    let listed = |name: &str, merged_at: Value| {
        forge(&printing(
            name,
            &json!([{ "reference": "!1", "merged_at": merged_at, "change": pull(json!([])) }]),
        ))
        .merged(1)
        .unwrap()
    };
    let read = listed("merged-at", json!("2026-11-27T10:30:00Z"));
    assert_eq!(read[0].merged, Moment::parse("2026-11-27T10:30:00Z").ok());
    assert!(read[0].change.is_ok());
    assert_eq!(listed("merged-at-none", Value::Null)[0].merged, None);
    let wrong = listed("merged-at-wrong", json!("soon"));
    assert_eq!(
        wrong[0].change.as_ref().unwrap_err().0,
        "merged_at: \"soon\" is not a time such as 2026-11-27T04:15:25Z"
    );
}

#[test]
fn a_change_may_say_it_is_a_draft_its_labels_and_where_it_merges() {
    let mut said = pull(json!([]));
    said["draft"] = json!(true);
    said["labels"] = json!(["hold"]);
    said["into"] = json!("feature/search");
    said["default_branch"] = json!("main");
    said["onto"] = json!("c".repeat(40));
    said["approvals"] = json!([{ "by": "alice", "at": "b".repeat(40) }]);
    said["from_outside"] = json!(true);
    said["behind"] = json!(2);
    said["number"] = json!(42);
    let proposed = forge(&printing("proposed", &said))
        .change("42")
        .unwrap()
        .proposed;
    assert!(proposed.draft);
    assert!(proposed.from_outside);
    assert_eq!(proposed.behind, Some(Ok(2)));
    assert_eq!(proposed.number, Some(42));
    assert_eq!(proposed.labels, ["hold"]);
    assert_eq!(proposed.into.as_deref(), Some("feature/search"));
    assert_eq!(proposed.default_branch.as_deref(), Some("main"));
    assert_eq!(proposed.onto, Sha::parse(&"c".repeat(40)).ok());
    assert_eq!(
        proposed.approvals,
        [mergelint_model::Approval {
            by: "alice".to_owned(),
            at: Sha::parse(&"b".repeat(40)).unwrap()
        }]
    );
    let plain = forge(&printing("proposed-plain", &pull(json!([]))))
        .change("42")
        .unwrap()
        .proposed;
    assert_eq!(plain, mergelint_model::Proposed::default());
    let mut wrong = pull(json!([]));
    wrong["draft"] = json!("yes");
    assert_eq!(
        forge(&printing("proposed-wrong", &wrong))
            .change("42")
            .unwrap_err()
            .0,
        "draft is not true or false"
    );
    let mut unapproved = pull(json!([]));
    unapproved["approvals"] = json!([{ "by": "alice", "at": "HEAD" }]);
    assert_eq!(
        forge(&printing("proposed-unapproved", &unapproved))
            .change("42")
            .unwrap_err()
            .0,
        "an approval's at is not a commit"
    );
    let mut ahead = pull(json!([]));
    ahead["behind"] = json!(-1);
    assert_eq!(
        forge(&printing("proposed-ahead", &ahead))
            .change("42")
            .unwrap_err()
            .0,
        "behind is not a whole number of commits"
    );
    let mut nowhere = pull(json!([]));
    nowhere["onto"] = json!("main");
    assert_eq!(
        forge(&printing("proposed-nowhere", &nowhere))
            .change("42")
            .unwrap_err()
            .0,
        "onto is not a commit"
    );
    for number in [json!("42"), json!(-1), json!(4.5)] {
        let mut unnumbered = pull(json!([]));
        unnumbered["number"] = number;
        assert_eq!(
            forge(&printing("proposed-unnumbered", &unnumbered))
                .change("42")
                .unwrap_err()
                .0,
            "number is not a whole number"
        );
    }
}

#[test]
fn the_command_is_asked_to_mark_a_change_ready_at_its_head() {
    let head = Sha::parse(&"b".repeat(40)).unwrap();
    let asking = printing("ready", &json!({}));
    forge(&asking).ready("!42", &head).unwrap();
    assert_eq!(
        fs::read_to_string(folder("ready").join("asked")).unwrap(),
        format!("ready\n!42\n{}\n", "b".repeat(40))
    );
    let refusing = script("ready-refused", "echo 'it is closed' >&2; exit 1");
    assert!(
        forge(&refusing)
            .ready("!42", &head)
            .unwrap_err()
            .0
            .contains("it is closed")
    );
}

#[test]
fn the_command_is_given_the_title_and_message_of_the_landing_commit_on_standard_input() {
    let head = Sha::parse(&"b".repeat(40)).unwrap();
    let written = folder("land-written").join("written");

    let lands = script(
        "land-written",
        &format!(
            "/bin/cat > '{}'; echo '{{\"landed_as\":\"{}\"}}'",
            written.display(),
            "c".repeat(40)
        ),
    );
    forge(&lands)
        .land(
            "!42",
            &head,
            &mergelint_ports::Merging {
                method: Some("squash"),
                title: Some(mergelint_ports::Title::Change(
                    "fix(list): stop the flicker",
                )),
                message: Some("Mergelint-Record: mergelint-checks sha=b result=pass"),
            },
        )
        .unwrap();
    let given: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&written).unwrap()).unwrap();
    assert_eq!(
        given,
        json!({
            "title": "fix(list): stop the flicker",
            "message": "Mergelint-Record: mergelint-checks sha=b result=pass"
        })
    );
}

#[test]
fn a_change_may_say_it_is_open_closed_or_merged_and_nothing_else() {
    let stated = |state: Value| {
        let mut said = pull(json!([]));
        said["state"] = state;
        forge(&printing("stated", &said))
            .change("42")
            .map(|change| change.proposed.state)
            .map_err(|error| error.0)
    };
    assert_eq!(stated(Value::Null), Ok(mergelint_model::State::Open));
    assert_eq!(stated(json!("open")), Ok(mergelint_model::State::Open));
    assert_eq!(stated(json!("closed")), Ok(mergelint_model::State::Closed));
    assert_eq!(stated(json!("merged")), Ok(mergelint_model::State::Merged));
    for wrong in [json!("MERGED"), json!("draft"), json!(true)] {
        assert_eq!(
            stated(wrong),
            Err("state is not open, closed or merged".to_owned())
        );
    }
}

#[test]
fn the_command_is_asked_for_the_rules_at_a_commit() {
    let head = Sha::parse(&"b".repeat(40)).unwrap();
    let asking = printing("rules-at", &json!({ "text": "extends = []\n" }));
    assert_eq!(
        forge(&asking).rules_at(&head).unwrap().as_deref(),
        Some("extends = []\n")
    );
    assert_eq!(
        fs::read_to_string(folder("rules-at").join("asked")).unwrap(),
        format!("rules\n{}\n", "b".repeat(40))
    );
}

#[test]
fn a_change_may_give_the_lines_it_adds_and_removes_and_say_which_it_left_out() {
    let mut said = pull(json!([]));
    said["lines"] = json!([
        { "path": "src/list.rs", "added": ["    #[ignore]"], "removed": ["    #[test]"] },
        { "path": "src/huge.rs", "left_out": true },
        { "path": "logo.png" }
    ]);
    let lines = forge(&printing("lines", &said)).change("42").unwrap().lines;
    assert_eq!(
        lines,
        Some(Ok(vec![
            mergelint_model::FileLines {
                path: "src/list.rs".to_owned(),
                added: vec!["    #[ignore]".to_owned()],
                removed: vec!["    #[test]".to_owned()],
                left_out: false,
            },
            mergelint_model::FileLines::left_out("src/huge.rs"),
            mergelint_model::FileLines {
                path: "logo.png".to_owned(),
                added: Vec::new(),
                removed: Vec::new(),
                left_out: false,
            },
        ]))
    );
    let plain = forge(&printing("lines-plain", &pull(json!([]))));
    let unlisted = plain.change("42").unwrap();
    assert_eq!(unlisted.lines, None);
    assert_eq!(
        plain.lines("42", &unlisted).unwrap_err().0,
        "the forge does not give the lines a change adds and removes"
    );
    let mut wrong = pull(json!([]));
    wrong["lines"] = json!([{ "path": "src/list.rs", "added": "#[ignore]" }]);
    assert_eq!(
        forge(&printing("lines-wrong", &wrong))
            .change("42")
            .unwrap_err()
            .0,
        "a file's added is not a list"
    );
}
