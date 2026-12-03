#![cfg(unix)]

use mergelint_fakes::github::{
    Commit, Pull, check_run, comment, commit_files, compared, compared_through, own, pull_files,
    review,
};
use mergelint_fakes::{fresh_folder, github_cli};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const CONFIG: &str = "extends = [\"mergelint/recommended\", \"pstack/recommended\"]\n";

fn judged(name: &str, config: Option<&str>, comments: &[(&str, String)]) -> Output {
    asked(name, config, comments, &["can-merge", "7"])
}

fn asked(
    name: &str,
    config: Option<&str>,
    comments: &[(&str, String)],
    arguments: &[&str],
) -> Output {
    fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    asked_where_prepared(name, config, comments, arguments)
}

fn asked_where_prepared(
    name: &str,
    config: Option<&str>,
    comments: &[(&str, String)],
    arguments: &[&str],
) -> Output {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let tools = folder.join("tools");
    github_cli(&tools, &folder).unwrap();
    if let Some(config) = config {
        fs::write(folder.join("mergelint.toml"), config).unwrap();
    }
    let mut pull = Pull::at(&"b".repeat(40));
    pull.comments = comments
        .iter()
        .enumerate()
        .map(|(index, (writer, body))| {
            let association = if *writer == "passerby" {
                "NONE"
            } else {
                "MEMBER"
            };
            comment(writer, association, body, &format!("{index:02}"))
        })
        .collect();
    pull.files = vec!["db/migrations/001.sql".to_owned()];
    pull.checks = vec![check_run("test", "COMPLETED", "FAILURE")];
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(arguments)
        .current_dir(&folder)
        .env("PATH", format!("{}:/bin:/usr/bin", tools.display()))
        .env("GITHUB_REPOSITORY", "acme/widgets")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

fn checks() -> (&'static str, String) {
    (
        "octo",
        format!("mergelint-checks sha={} result=pass", "b".repeat(40)),
    )
}

fn verdict(verdict: &str) -> String {
    format!("mergelint-verdict sha={} verdict={verdict}", "b".repeat(40))
}

#[test]
fn a_change_checked_and_verified_at_its_head_by_someone_else_can_merge() {
    let output = judged(
        "passes",
        Some(CONFIG),
        &[checks(), ("hubot", verdict("PASS"))],
    );
    assert_eq!(text(output.stdout), "can merge\n");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn a_change_nobody_checked_or_verified_cannot_merge_and_exits_1() {
    let output = judged(
        "unverified",
        Some(CONFIG),
        &[("hubot", "Looks fine.".to_owned())],
    );
    let head = "b".repeat(40);
    assert_eq!(
        text(output.stdout),
        format!(
            "error  mergelint/checks-pass-at-head  no checks were recorded at head {head}\nerror  mergelint/verdict-covers-head  no verdict was recorded at head {head}\ncannot merge\n"
        )
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_verdict_without_checks_at_head_does_not_let_a_change_merge() {
    let output = judged("unchecked", Some(CONFIG), &[("hubot", verdict("PASS"))]);
    assert_eq!(
        text(output.stdout),
        format!(
            "error  mergelint/checks-pass-at-head  no checks were recorded at head {}\ncannot merge\n",
            "b".repeat(40)
        )
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn the_authors_own_verdict_does_not_let_a_change_merge() {
    let output = judged("own", Some(CONFIG), &[checks(), ("octo", verdict("PASS"))]);
    assert_eq!(
        text(output.stdout),
        "error  pstack/author-not-verifier  the change's author recorded a verdict on its own head\ncannot merge\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_verdict_from_someone_who_cannot_write_to_the_repository_does_not_count() {
    let comments = [("passerby", format!("{} by=verifier", verdict("PASS")))];
    let output = judged("outsider", Some(CONFIG), &comments);
    let shown = text(output.stdout);
    assert!(
        shown.contains("error  mergelint/verdict-covers-head  no verdict was recorded at head"),
        "{shown}"
    );
    assert!(
        shown.contains(
            "warn   mergelint/records-hold-together  passerby may not write records here"
        ),
        "{shown}"
    );
    assert!(shown.ends_with("\ncannot merge\n"), "{shown}");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_warning_is_shown_and_does_not_stop_the_merge() {
    let comments = [
        checks(),
        ("hubot", verdict("PASS")),
        ("hubot", "mergelint-checks sha=short result=pass".to_owned()),
    ];
    let output = judged("warned", Some(CONFIG), &comments);
    let shown = text(output.stdout);
    assert!(
        shown.starts_with(
            "warn   mergelint/records-hold-together  not a full lowercase commit hash: short"
        ),
        "{shown}"
    );
    assert!(shown.ends_with("\ncan merge\n"), "{shown}");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn a_directory_without_the_file_is_an_error_not_a_pass() {
    let output = judged("unconfigured", None, &[("hubot", verdict("PASS"))]);
    assert!(output.stdout.is_empty());
    assert!(
        text(output.stderr)
            .starts_with("mergelint: mergelint.toml could not be read in this directory")
    );
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn a_file_that_names_an_unknown_rule_is_an_error_not_a_pass() {
    let config = "[rules]\n\"team/missing\" = \"error\"\n";
    let output = judged("unknown", Some(config), &[("hubot", verdict("PASS"))]);
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint.toml: nothing defines the rule team/missing\n"
    );
    assert_eq!(output.status.code(), Some(3));
}

const DECLARING: &str = "[rule.\"team/migration-needs-plan\"]\nsummary = \"A migration comes with a plan.\"\nwhen = { paths = [\"db/migrations/**\"] }\nrequire = { heading = \"Migration plan\" }\n";

#[test]
fn a_rule_the_repository_declares_is_judged_like_any_other() {
    let output = judged("declared", Some(DECLARING), &[]);
    assert_eq!(
        text(output.stdout),
        "error  team/migration-needs-plan  the description has no heading \"Migration plan\"\ncannot merge\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_declared_rule_can_be_loosened_under_rules_like_any_other() {
    let config = format!("{DECLARING}\n[rules]\n\"team/migration-needs-plan\" = \"warn\"\n");
    let output = judged("loosened", Some(&config), &[]);
    assert!(text(output.stdout).ends_with("\ncan merge\n"));
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn a_rule_declared_under_a_plugins_name_is_refused() {
    let config = DECLARING.replace("team/", "pstack/");
    let output = judged("reserved", Some(&config), &[]);
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint.toml: the rule pstack/migration-needs-plan is declared under the name of an installed plugin; use a name of your own, such as team/migration-needs-plan\n"
    );
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn a_repository_that_requires_ci_is_stopped_by_a_failed_ci_check() {
    let config = "[rules]\n\"mergelint/ci-passes\" = \"error\"\n";
    let output = judged("ci", Some(config), &[]);
    assert_eq!(
        text(output.stdout),
        "error  mergelint/ci-passes  the CI check \"test\" failed\ncannot merge\n"
    );
    assert_eq!(output.status.code(), Some(1));
}

fn next(name: &str, comments: &[(&str, String)], role: &[&str]) -> String {
    let arguments = [&["next", "7"], role].concat();
    let output = asked(name, Some(CONFIG), comments, &arguments);
    assert_eq!(output.status.code(), Some(0));
    text(output.stdout)
}

#[test]
fn next_names_the_one_thing_to_do_and_who_does_it() {
    let head = "b".repeat(40);
    assert_eq!(
        next("next-unchecked", &[], &[]),
        format!(
            "author: run `mergelint check 7` in a clean checkout of the head (no checks were recorded at head {head})\n"
        )
    );
    assert_eq!(
        next("next-unverified", &[checks()], &[]),
        format!(
            "verifier: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
        )
    );
    assert_eq!(
        next("next-done", &[checks(), ("hubot", verdict("PASS"))], &[]),
        "done: can merge\n"
    );
}

#[test]
fn next_answers_for_the_role_that_asks() {
    let head = "b".repeat(40);
    assert_eq!(
        next("next-as-author", &[], &["--as", "author"]),
        format!(
            "do: run `mergelint check 7` in a clean checkout of the head (no checks were recorded at head {head})\n"
        )
    );
    assert_eq!(
        next("next-verifier-waits", &[], &["--as", "verifier"]),
        "wait: the author acts first: run `mergelint check 7` in a clean checkout of the head\n"
    );
    assert_eq!(
        next("next-author-waits", &[checks()], &["--as", "author"]),
        format!(
            "wait: the verifier acts first: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}`\n"
        )
    );
    assert_eq!(
        next(
            "next-failed",
            &[checks(), ("hubot", verdict("FAIL"))],
            &["--as", "author"]
        ),
        format!(
            "do: address what the verifier found and push a new commit (the newest verdict at head {head} is FAIL)\n"
        )
    );
}

#[test]
fn a_repository_can_name_its_own_command_as_the_forge() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "own-forge").unwrap();
    let head = "b".repeat(40);
    let reply = format!(
        "{{\"head\":\"{head}\",\"opened_by\":{{\"name\":\"octo\",\"agent\":false}},\"title\":\"t\",\"body\":\"b\",\"paths\":[],\"ci\":[],\"comments\":[{{\"writer\":\"hubot\",\"may_record\":true,\"text\":\"mergelint-checks sha={head} result=pass\"}}]}}"
    );
    fs::write(folder.join("reply.json"), reply).unwrap();
    let program = mergelint_fakes::script(
        &folder,
        "our-forge",
        &format!(
            "case \"$1\" in rules) echo '{{\"text\":null}}' ;; *) /bin/cat '{}' ;; esac",
            folder.join("reply.json").display()
        ),
    )
    .unwrap();
    let config = format!(
        "extends = [\"mergelint/recommended\"]\n\n[forge]\ncommand = \"{}\"\n",
        program.display()
    );
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    mergelint_fakes::landed(&folder).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["next", "!42"])
        .current_dir(&folder)
        .env("PATH", "/bin:/usr/bin")
        .output()
        .unwrap();
    assert_eq!(
        text(output.stdout),
        format!(
            "verifier: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict !42 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
        )
    );
}

const DEPTHS: &str = "extends = [\"mergelint/recommended\"]\n\n[[verify]]\nname = \"light\"\nonly = [\"db/**\"]\nask = \"Read the migration and run it once.\"\n\n[[verify]]\nname = \"full\"\n";

#[test]
fn a_verifier_is_told_how_deep_this_change_is_to_be_verified() {
    let head = "b".repeat(40);
    let told = asked(
        "next-depth",
        Some(DEPTHS),
        &[checks()],
        &["next", "7", "--as", "verifier"],
    );
    assert_eq!(
        text(told.stdout),
        format!(
            "do: verify the head at the depth `light` (Read the migration and run it once.), then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
        )
    );
    let at_that_depth = format!("{} depth=light", verdict("PASS"));
    let covered = judged(
        "can-merge-depth",
        Some(DEPTHS),
        &[checks(), ("hubot", at_that_depth)],
    );
    assert_eq!(text(covered.stdout), "can merge\n");
    assert_eq!(covered.status.code(), Some(0));
}

#[test]
fn a_change_at_the_depth_none_can_merge_on_its_checks_alone() {
    let config = "extends = [\"mergelint/recommended\"]\n\n[[verify]]\nname = \"none\"\nonly = [\"db/**\"]\n";
    let unchecked = judged("can-merge-none-unchecked", Some(config), &[]);
    assert_eq!(unchecked.status.code(), Some(1));
    let checked = judged("can-merge-none", Some(config), &[checks()]);
    assert_eq!(text(checked.stdout), "can merge\n");
    assert_eq!(checked.status.code(), Some(0));
    let failed = judged(
        "can-merge-none-failed",
        Some(config),
        &[checks(), ("hubot", verdict("FAIL"))],
    );
    assert_eq!(failed.status.code(), Some(1));
}

#[test]
fn a_depth_that_could_never_apply_is_refused_before_anything_is_judged() {
    let config = "extends = []\n\n[[verify]]\nname = \"full\"\n\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\n";
    let output = judged("depth-unreachable", Some(config), &[]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint.toml: [[verify]] the depth \"full\" has no only, so it takes every change and the depths after it can never apply; put it last\n"
    );
}

#[test]
fn a_file_moved_out_of_where_the_deeper_depth_applies_does_not_make_the_change_lighter() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "depth-moved").unwrap();
    let tools = folder.join("tools");
    github_cli(&tools, &folder).unwrap();
    let config = "extends = [\"mergelint/recommended\"]\n\n[[verify]]\nname = \"none\"\nonly = [\"docs/**\"]\n";
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    let mut pull = Pull::at(&"b".repeat(40));
    let (who, checked) = checks();
    pull.comments = vec![comment(who, "MEMBER", &checked, "00")];
    pull.renamed = vec!["docs/guide.md".to_owned()];
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    fs::write(
        folder.join("rest.json"),
        pull_files(&[("docs/guide.md", Some("src/guide.rs"))]),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["can-merge", "7"])
        .current_dir(&folder)
        .env("PATH", &tools)
        .env("GITHUB_REPOSITORY", "acme/widgets")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap();
    assert_eq!(
        text(output.stdout),
        format!(
            "error  mergelint/verdict-covers-head  no verdict was recorded at head {}\ncannot merge\n",
            "b".repeat(40)
        )
    );
    assert_eq!(output.status.code(), Some(1));
}

fn started(by: &str) -> (&'static str, String) {
    (
        "octo",
        format!("mergelint-verify-start sha={} by={by}", "b".repeat(40)),
    )
}

#[test]
fn a_verifier_waits_while_another_one_has_started_on_the_same_head() {
    let head = "b".repeat(40);
    let held = [checks(), started("verifier-b")];
    let config = "extends = [\"mergelint/recommended\"]\n";
    let says = |name: &str, arguments: &[&str]| {
        let output = asked(name, Some(config), &held, arguments);
        (text(output.stdout), output.status.code())
    };
    assert_eq!(
        says("held-next-other", &["next", "7", "--as", "verifier"]),
        (
            "wait: `verifier-b` started verifying this head; take it over with `mergelint verify-start 7 --by <your name> --take-over` only if they have stopped\n".to_owned(),
            Some(0)
        )
    );
    assert_eq!(
        says(
            "held-next-other-named",
            &["next", "7", "--as", "verifier", "--by", "verifier-a"]
        )
        .0,
        "wait: `verifier-b` started verifying this head; take it over with `mergelint verify-start 7 --by <your name> --take-over` only if they have stopped\n"
    );
    assert_eq!(
        says(
            "held-next-holder",
            &["next", "7", "--by", "verifier-b", "--as", "verifier"]
        )
        .0,
        format!(
            "do: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by verifier-b --head {head}` (no verdict was recorded at head {head})\n"
        )
    );
    assert_eq!(
        says("held-next-anyone", &["next", "7"]).0,
        format!(
            "verifier: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head}; `verifier-b` has started)\n"
        )
    );
    assert_eq!(
        says("held-start-other", &["verify-start", "7", "--by", "verifier-a"]),
        (
            "wait: `verifier-b` started verifying this head; take it over with `mergelint verify-start 7 --by <your name> --take-over` only if they have stopped\n".to_owned(),
            Some(1)
        )
    );
    assert_eq!(
        says(
            "held-start-holder",
            &["verify-start", "7", "--by", "verifier-b"]
        ),
        (
            format!(
                "started: verifier-b is verifying {head}; record the verdict with `mergelint verdict 7 <verdict> --by verifier-b --head {head}`\n"
            ),
            Some(0)
        )
    );
    assert_eq!(
        says("held-can-merge", &["can-merge", "7"]).0,
        format!(
            "error  mergelint/verdict-covers-head  no verdict was recorded at head {head}\ncannot merge\n"
        )
    );
}

#[test]
fn starting_on_a_change_that_can_merge_already_writes_nothing_and_says_so() {
    let head = "b".repeat(40);
    let folder_name = "start-nothing-owed";
    let output = asked(
        folder_name,
        Some("extends = [\"mergelint/recommended\"]\n"),
        &[checks(), ("hubot", verdict("PASS"))],
        &["verify-start", "7", "--by", "verifier-a"],
    );
    assert_eq!(
        text(output.stdout),
        format!("done: can merge; there is nothing to verify at {head}\n")
    );
    assert_eq!(output.status.code(), Some(0));
    let posted = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(folder_name)
        .join("posted");
    assert!(!posted.exists());
}

#[test]
fn land_merges_a_pull_request_that_can_merge_and_nothing_else() {
    let head = "b".repeat(40);
    let merged = "e".repeat(40);
    let config = "extends = [\"mergelint/recommended\"]\n\n[land]\nmethod = \"squash\"\n";
    let folder = |name: &str| PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    for name in ["land-refused", "land-done"] {
        let _ = fs::remove_dir_all(folder(name));
        fs::create_dir_all(folder(name)).unwrap();
        fs::write(
            folder(name).join("merge.json"),
            format!("{{\"sha\":\"{merged}\",\"merged\":true}}"),
        )
        .unwrap();
    }
    let refused = asked_where_prepared(
        "land-refused",
        Some(config),
        &[checks()],
        &["land", "7", "--by", "lander"],
    );
    assert_eq!(
        text(refused.stdout),
        format!(
            "error  mergelint/verdict-covers-head  no verdict was recorded at head {head}\ncannot merge\nnothing was landed\n"
        )
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(!folder("land-refused").join("merged").exists());
    assert!(!folder("land-refused").join("posted").exists());
    let done = asked_where_prepared(
        "land-done",
        Some(config),
        &[checks(), ("hubot", verdict("PASS"))],
        &["land", "7", "--by", "lander"],
    );
    assert_eq!(text(done.stderr), "");
    assert_eq!(
        text(done.stdout),
        format!("landed {head} as {merged}; recorded\n")
    );
    assert_eq!(done.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(folder("land-done").join("merged-to")).unwrap(),
        "api\nrepos/acme/widgets/pulls/7/merge\n--method\nPUT\n--input\n-\n"
    );
    let asked_for: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder("land-done").join("merged")).unwrap())
            .unwrap();
    assert_eq!(
        asked_for,
        serde_json::json!({ "sha": head, "merge_method": "squash" })
    );
    assert!(
        fs::read_to_string(folder("land-done").join("posted"))
            .unwrap()
            .contains(&format!(
                "<!--\\nmergelint-landed sha={head} as={merged} by=lander\\n-->"
            ))
    );
}

#[test]
fn land_shows_the_warnings_it_landed_with_and_land_and_ready_refuse_a_change_from_elsewhere() {
    let head = "b".repeat(40);
    let merged = "e".repeat(40);
    let config = "extends = [\"mergelint/recommended\"]\n";
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("land-warned");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("merge.json"),
        format!("{{\"sha\":\"{merged}\",\"merged\":true}}"),
    )
    .unwrap();
    let records = [
        checks(),
        ("hubot", verdict("PASS")),
        ("octo", "mergelint-verdict verdict=PASS".to_owned()),
    ];
    let landed = asked_where_prepared("land-warned", Some(config), &records, &["land", "7"]);
    assert_eq!(
        text(landed.stdout),
        format!(
            "warn   mergelint/records-hold-together  sha is missing in the record \"mergelint-verdict verdict=PASS\"\nlanded {head} as {merged}; recorded\n"
        )
    );
    assert_eq!(landed.status.code(), Some(0));
    assert!(fs::read_to_string(folder.join("posted")).unwrap().contains(
        "found nothing that stops it. They gave 1 warning; `mergelint can-merge` shows it."
    ));
    for (name, reference, there) in [
        (
            "land-elsewhere",
            "https://github.com/elsewhere/widgets/pull/7",
            "github.com/elsewhere/widgets",
        ),
        (
            "land-other-host",
            "https://gitlab.com/acme/widgets/pull/7",
            "gitlab.com/acme/widgets",
        ),
    ] {
        for command in ["land", "ready"] {
            let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
            let _ = fs::remove_dir_all(&folder);
            let refused = asked(name, Some(config), &[], &[command, reference]);
            assert_eq!(refused.status.code(), Some(3), "{command}");
            assert_eq!(
                text(refused.stderr),
                format!(
                    "mergelint: {reference} is in {there}, and this is github.com/acme/widgets; mergelint lands a change or marks it ready only from its own repository, by the mergelint.toml that is there\n"
                )
            );
            assert!(
                !folder.join("asked").exists(),
                "the forge was asked nothing by {command}"
            );
        }
    }
}

const BUILDING: &str = "extends = [\"mergelint/recommended\"]\n\n[records]\nreverify = \"since-last-verdict\"\n\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read the diff.\"\n\n[[verify]]\nname = \"full\"\n";

fn failed_earlier() -> (&'static str, String) {
    (
        "hubot",
        format!(
            "mergelint-verdict sha={} verdict=FAIL by=verifier depth=full",
            "a".repeat(40)
        ),
    )
}

fn since_earlier(name: &str) {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let compared = format!(
        "{{\"status\":\"ahead\",\"ahead_by\":2,\"merge_base_commit\":{{\"sha\":\"{}\"}},\"files\":[{{\"filename\":\"docs/commands.md\"}}]}}",
        "a".repeat(40)
    );
    fs::write(folder.join("compare.json"), compared).unwrap();
}

#[test]
fn after_a_verdict_a_verifier_is_asked_for_what_changed_since_and_that_verdict_then_covers() {
    let (head, earlier) = ("b".repeat(40), "a".repeat(40));
    since_earlier("build-next");
    let told = asked_where_prepared(
        "build-next",
        Some(BUILDING),
        &[failed_earlier(), checks()],
        &["next", "7", "--as", "verifier"],
    );
    assert_eq!(
        text(told.stdout),
        format!(
            "do: read the FAIL at {earlier}, verify that what it found is put right and what changed since it, 2 commits at the depth `light` (Read the diff.), reading `git diff {earlier}..{head}` and the messages in `git log --reverse {earlier}..{head}`, then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
        )
    );
    let told: serde_json::Value = serde_json::from_slice(
        &asked_where_prepared(
            "build-next",
            Some(BUILDING),
            &[failed_earlier(), checks()],
            &["can-merge", "7", "--json"],
        )
        .stdout,
    )
    .unwrap();
    assert_eq!(
        told["verify"],
        serde_json::json!({
            "depth": "full",
            "ask": null,
            "since": { "after": earlier, "commits": 2, "depth": "light", "ask": "Read the diff." }
        })
    );
    let on_top = format!("{} depth=light after={earlier}", verdict("PASS"));
    let records = [failed_earlier(), checks(), ("hubot", on_top)];
    since_earlier("build-covered");
    let covered = asked_where_prepared(
        "build-covered",
        Some(BUILDING),
        &records,
        &["can-merge", "7"],
    );
    assert_eq!(text(covered.stdout), "can merge\n");
    let whole_only = BUILDING.replace(
        "reverify = \"since-last-verdict\"",
        "prefix = \"mergelint\"",
    );
    let refused = judged("build-refused", Some(&whole_only), &records);
    assert_eq!(
        text(refused.stdout),
        format!(
            "error  mergelint/verdict-covers-head  the newest verdict at head {head} is about what changed since {earlier}, and this repository asks for the whole change to be verified\ncannot merge\n"
        )
    );
}

#[test]
fn a_commit_without_a_pull_request_builds_on_a_verdict_at_a_commit_it_grew_from() {
    let (head, earlier) = ("b".repeat(40), "a".repeat(40));
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "build-commit").unwrap();
    let tools = folder.join("tools");
    github_cli(&tools, &folder).unwrap();
    fs::write(folder.join("mergelint.toml"), BUILDING).unwrap();
    let mut failed = Commit::at(&earlier);
    failed.comments = vec![comment("hubot", "MEMBER", &failed_earlier().1, "01")];
    fs::write(folder.join("before.json"), own(&[&failed])).unwrap();
    fs::write(
        folder.join("compare.json"),
        compared_through(&"9".repeat(40), &[&earlier, &head], &["docs/commands.md"]),
    )
    .unwrap();
    let run = |at_head: &[String], arguments: &[&str]| {
        let mut commit = Commit::at(&head);
        commit.comments = at_head
            .iter()
            .enumerate()
            .map(|(index, body)| comment("hubot", "MEMBER", body, &format!("1{index}")))
            .collect();
        fs::write(folder.join("graphql.json"), commit.reply()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .args(arguments)
            .current_dir(&folder)
            .env("PATH", &tools)
            .env("GITHUB_REPOSITORY", "acme/widgets")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .output()
            .unwrap()
    };
    let told = run(&[checks().1], &["next", &head, "--as", "verifier"]);
    assert_eq!(text(told.stderr), "");
    assert_eq!(
        text(told.stdout),
        format!(
            "do: read the FAIL at {earlier}, verify that what it found is put right and what changed since it, 2 commits at the depth `light` (Read the diff.), reading `git diff {earlier}..{head}` and the messages in `git log --reverse {earlier}..{head}`, then record it with `mergelint verdict {head} <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
        )
    );
    let on_top = format!("{} depth=light after={earlier}", verdict("PASS"));
    let covered = run(&[checks().1, on_top], &["can-merge", &head]);
    assert_eq!(text(covered.stdout), "can merge\n");
    let asked = fs::read_to_string(folder.join("asked")).unwrap();
    assert!(
        asked.contains(&format!(
            "repos/acme/widgets/compare/main...{head}?per_page=100&page=1"
        )),
        "{asked}"
    );
}

fn at(folder: &std::path::Path, environment: &[(&str, &str)], arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(arguments)
        .current_dir(folder)
        .env("PATH", folder.join("tools"))
        .env("GITHUB_REPOSITORY", "acme/widgets")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_SERVER_URL")
        .envs(environment.iter().copied())
        .output()
        .unwrap()
}

#[test]
fn a_change_opened_by_a_bot_is_not_verified_by_that_bot_under_its_own_account() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "bot-verifies-itself").unwrap();
    github_cli(&folder.join("tools"), &folder).unwrap();
    fs::write(folder.join("mergelint.toml"), CONFIG).unwrap();
    let head = "b".repeat(40);
    let mut pull = Pull::at(&head);
    pull.opened_by = "hubot".to_owned();
    pull.opened_by_a_bot = true;
    pull.comments = vec![
        comment("hubot", "MEMBER", &checks().1, "00"),
        comment("hubot", "MEMBER", &verdict("PASS"), "01"),
    ];
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    let judged = at(&folder, &[], &["can-merge", "7"]);
    assert_eq!(
        text(judged.stdout),
        "error  pstack/author-not-verifier  a verdict on the head comes from hubot, the account the author uses, and does not say who it is by\ncannot merge\n"
    );
    assert_eq!(judged.status.code(), Some(1));
}

#[test]
fn land_takes_its_own_host_from_the_server_the_environment_names() {
    let head = "b".repeat(40);
    let merged = "e".repeat(40);
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "land-own-server").unwrap();
    github_cli(&folder.join("tools"), &folder).unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n",
    )
    .unwrap();
    fs::write(
        folder.join("merge.json"),
        format!("{{\"sha\":\"{merged}\",\"merged\":true}}"),
    )
    .unwrap();
    let mut pull = Pull::at(&head);
    pull.comments = vec![
        comment("hubot", "MEMBER", &checks().1, "00"),
        comment("hubot", "MEMBER", &verdict("PASS"), "01"),
    ];
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    let server = [("GITHUB_SERVER_URL", "https://GHE.example.com/")];
    let elsewhere = at(
        &folder,
        &server,
        &["land", "https://github.com/acme/widgets/pull/7"],
    );
    assert_eq!(
        text(elsewhere.stderr),
        "mergelint: https://github.com/acme/widgets/pull/7 is in github.com/acme/widgets, and this is GHE.example.com/acme/widgets; mergelint lands a change or marks it ready only from its own repository, by the mergelint.toml that is there\n"
    );
    assert_eq!(elsewhere.status.code(), Some(3));
    assert!(!folder.join("asked").exists());
    let here = at(
        &folder,
        &server,
        &["land", "https://ghe.example.com/acme/widgets/pull/7"],
    );
    assert_eq!(text(here.stderr), "");
    assert_eq!(
        text(here.stdout),
        format!("landed {head} as {merged}; recorded\n")
    );
    let asked = fs::read_to_string(folder.join("asked")).unwrap();
    assert!(asked.contains("--hostname\nGHE.example.com\n"), "{asked}");
    for tidied in ["acme/widgets/", "acme/widgets.git"] {
        let named = at(
            &folder,
            &[("GITHUB_REPOSITORY", tidied), server[0]],
            &["can-merge", "7"],
        );
        assert_eq!(text(named.stdout), "can merge\n", "{tidied}");
    }
    for nowhere in ["ghe.example.com", "https://ghe.example.com/github"] {
        let refused = at(
            &folder,
            &[("GITHUB_SERVER_URL", nowhere)],
            &["can-merge", "7"],
        );
        assert_eq!(
            text(refused.stderr),
            format!(
                "mergelint: GITHUB_SERVER_URL is {nowhere}, which is not the address of a host such as https://github.example.com\n"
            )
        );
        assert_eq!(refused.status.code(), Some(3));
    }
}

#[test]
fn a_person_who_names_themselves_as_the_verifier_of_their_own_change_is_not_one() {
    for (name, spelled) in [
        ("names-themselves", "octo"),
        ("names-themselves-in-capitals", "Octo"),
    ] {
        let named = format!("{} by={spelled}", verdict("PASS"));
        let judged = judged(name, Some(CONFIG), &[checks(), ("hubot", named)]);
        assert_eq!(
            text(judged.stdout),
            "error  pstack/author-not-verifier  the change's author recorded a verdict on its own head\ncannot merge\n",
            "{spelled}"
        );
        assert_eq!(judged.status.code(), Some(1));
    }
}

#[test]
fn a_verdict_is_offered_to_build_on_only_where_the_rules_would_take_what_is_built_on_it() {
    let (head, earlier) = ("b".repeat(40), "a".repeat(40));
    let whole = format!(
        "do: verify the head at the depth `full` (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
    );
    let built_on = format!(
        "do: read the verdict at {earlier} and verify what changed since it, 2 commits at the depth `light` (Read the diff.), reading `git diff {earlier}..{head}` and the messages in `git log --reverse {earlier}..{head}`, then record it with `mergelint verdict 7 <verdict> --by <your name> --head {head}` (no verdict was recorded at head {head})\n"
    );
    let with_pstack = BUILDING.replace(
        "extends = [\"mergelint/recommended\"]",
        "extends = [\"mergelint/recommended\", \"pstack/recommended\"]",
    );
    let the_authors_own = (
        "octo",
        format!("mergelint-verdict sha={earlier} verdict=PASS depth=full"),
    );
    let only_light = (
        "hubot",
        format!("mergelint-verdict sha={earlier} verdict=PASS by=verifier depth=light"),
    );
    for (name, config, earlier_verdict, told) in [
        (
            "offer-authors-own-allowed",
            BUILDING,
            &the_authors_own,
            &built_on,
        ),
        (
            "offer-authors-own-refused",
            with_pstack.as_str(),
            &the_authors_own,
            &whole,
        ),
        ("offer-nothing-covers", BUILDING, &only_light, &whole),
    ] {
        since_earlier(name);
        let asked = asked_where_prepared(
            name,
            Some(config),
            &[earlier_verdict.clone(), checks()],
            &["next", "7", "--as", "verifier"],
        );
        assert_eq!(text(asked.stderr), "", "{name}");
        assert_eq!(&text(asked.stdout), told, "{name}");
    }
}

#[test]
fn a_change_is_judged_by_the_rules_on_the_default_branch_not_by_the_ones_it_brings() {
    let loosened = "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/verdict-covers-head\" = \"off\"\n";
    let alone = asked(
        "rules-here",
        Some(loosened),
        &[checks()],
        &["can-merge", "7"],
    );
    assert_eq!(text(alone.stdout), "can merge\n");
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "rules-there").unwrap();
    let kept = serde_json::json!({ "data": { "repository": { "object": {
        "text": "extends = [\"mergelint/recommended\"]\n",
        "isTruncated": false,
        "isBinary": false
    } } } });
    fs::write(folder.join("rules.json"), kept.to_string()).unwrap();
    let judged = asked_where_prepared(
        "rules-there",
        Some(loosened),
        &[checks()],
        &["can-merge", "7"],
    );
    assert_eq!(text(judged.stderr), "");
    assert_eq!(
        text(judged.stdout),
        format!(
            "error  mergelint/verdict-covers-head  no verdict was recorded at head {}\ncannot merge\n",
            "b".repeat(40)
        )
    );
    let landed = asked_where_prepared("rules-there", Some(loosened), &[checks()], &["land", "7"]);
    let shown = text(landed.stdout);
    assert!(
        shown.ends_with("cannot merge\nnothing was landed\n"),
        "{shown}"
    );
    assert_eq!(landed.status.code(), Some(1));
    assert!(!folder.join("merged").exists());
    fs::write(
        folder.join("rules.json"),
        serde_json::json!({ "data": { "repository": { "object": {
            "text": "extends = [\"nobody/nothing\"]\n",
            "isTruncated": false,
            "isBinary": false
        } } } })
        .to_string(),
    )
    .unwrap();
    let unknown = asked_where_prepared(
        "rules-there",
        Some(loosened),
        &[checks()],
        &["can-merge", "7"],
    );
    assert_eq!(unknown.status.code(), Some(3));
    let said = text(unknown.stderr);
    assert!(said.starts_with("mergelint: "), "{said}");
}

#[test]
fn the_accounts_whose_records_count_are_the_ones_the_default_branch_names() {
    let trusting = "extends = [\"mergelint/recommended\"]\n\n[records]\nwriters = [\"passerby\"]\n";
    let records = [checks(), ("passerby", verdict("PASS"))];
    let alone = asked(
        "writers-here",
        Some(trusting),
        &records,
        &["can-merge", "7"],
    );
    assert_eq!(text(alone.stdout), "can merge\n");
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "writers-there").unwrap();
    let kept = serde_json::json!({ "data": { "repository": { "object": {
        "text": "extends = [\"mergelint/recommended\"]\n",
        "isTruncated": false,
        "isBinary": false
    } } } });
    fs::write(folder.join("rules.json"), kept.to_string()).unwrap();
    let judged = asked_where_prepared(
        "writers-there",
        Some(trusting),
        &records,
        &["can-merge", "7"],
    );
    assert_eq!(
        text(judged.stdout),
        format!(
            "warn   mergelint/records-hold-together  passerby may not write records here, so this one does not count: \"mergelint-verdict sha={head} verdict=PASS\"\nerror  mergelint/verdict-covers-head  no verdict was recorded at head {head}\ncannot merge\n",
            head = "b".repeat(40)
        )
    );
}

#[test]
fn where_only_the_change_can_say_which_repository_it_is_in_naming_it_by_its_url_is_suggested() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "rules-then-nowhere").unwrap();
    let tools = folder.join("tools");
    github_cli(&tools, &folder).unwrap();
    let program = mergelint_fakes::script(
        &folder,
        "our-forge",
        "case \"$1\" in rules) echo '{\"text\":\"extends = [\\\"mergelint/recommended\\\"]\"}' ;; *) exit 9 ;; esac",
    )
    .unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        format!(
            "extends = [\"mergelint/recommended\"]\n\n[forge]\ncommand = \"{}\"\n",
            program.display()
        ),
    )
    .unwrap();
    mergelint_fakes::landed(&folder).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["can-merge", "7"])
        .current_dir(&folder)
        .env("PATH", format!("{}:/bin:/usr/bin", tools.display()))
        .env("GIT_CEILING_DIRECTORIES", folder.parent().unwrap())
        .env_remove("GITHUB_REPOSITORY")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint cannot tell which repository this is; set GITHUB_REPOSITORY to owner/name, add an origin remote, or name the change by its URL\n"
    );
}

#[test]
fn a_finding_owed_by_the_author_keeps_its_action_in_json() {
    let failed = asked(
        "json-author",
        Some("extends = [\"mergelint/recommended\"]\n"),
        &[checks(), ("hubot", verdict("FAIL"))],
        &["can-merge", "7", "--json"],
    );
    let failed: serde_json::Value = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(
        (
            &failed["findings"][0]["owed_by"],
            &failed["findings"][0]["action"]
        ),
        (
            &serde_json::json!("author"),
            &serde_json::json!("address what the verifier found and push a new commit")
        )
    );
}

#[test]
fn can_merge_and_next_say_the_same_in_json() {
    let head = "b".repeat(40);
    let config = "extends = [\"mergelint/recommended\"]\n";
    let json =
        |output: Output| -> serde_json::Value { serde_json::from_slice(&output.stdout).unwrap() };
    let blocked = asked(
        "json-blocked",
        Some(config),
        &[checks()],
        &["can-merge", "7", "--json"],
    );
    assert_eq!(blocked.status.code(), Some(1));
    assert_eq!(
        json(blocked),
        serde_json::json!({
            "can_merge": false,
            "head": head,
            "onto": mergelint_fakes::github::ONTO,
            "records": {
                "checks": [{
                    "kind": "checks",
                    "sha": head,
                    "passed": true,
                    "by": "octo",
                    "account": "octo",
                    "comment": "comment-00",
                    "check": null,
                    "depth": null,
                    "since": null,
                    "after": null,
                    "replaces": null,
                    "ms": null,
                    "fields": { "sha": head, "result": "pass" }
                }],
                "verdict": null,
                "replaces": [],
                "started": []
            },
            "verify": { "depth": null, "ask": null, "since": null },
            "findings": [{
                "rule": "mergelint/verdict-covers-head",
                "level": "error",
                "message": format!("no verdict was recorded at head {head}"),
                "owed_by": "verifier",
                "action": "verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head ".to_owned() + &head + "`",
                "held_by": null
            }]
        })
    );
    let mine = asked(
        "json-next-verifier",
        Some(config),
        &[checks()],
        &[
            "next",
            "7",
            "--as",
            "verifier",
            "--by",
            "verifier-a",
            "--json",
        ],
    );
    assert_eq!(mine.status.code(), Some(0));
    assert_eq!(
        json(mine),
        serde_json::json!({
            "answer": "do",
            "who": "verifier",
            "action": format!("verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by verifier-a --head {head}`"),
            "because": format!("no verdict was recorded at head {head}"),
            "held_by": null
        })
    );
    let held = [checks(), started("verifier-b")];
    let waiting = asked(
        "json-held-other",
        Some(config),
        &held,
        &[
            "next",
            "7",
            "--as",
            "verifier",
            "--by",
            "verifier-a",
            "--json",
        ],
    );
    assert_eq!(
        json(waiting),
        serde_json::json!({
            "answer": "wait",
            "who": "verifier",
            "action": format!("verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by verifier-a --head {head}`"),
            "because": "`verifier-b` started verifying this head; take it over with `mergelint verify-start 7 --by <your name> --take-over` only if they have stopped",
            "held_by": "verifier-b"
        })
    );
    let holding = asked(
        "json-held-holder",
        Some(config),
        &held,
        &[
            "next",
            "7",
            "--as",
            "verifier",
            "--by",
            "verifier-b",
            "--json",
        ],
    );
    let holding = json(holding);
    assert_eq!(
        (&holding["answer"], &holding["held_by"]),
        (&serde_json::json!("do"), &serde_json::json!("verifier-b"))
    );
    let deep = format!(
        "{config}\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read it.\"\n\n[[verify]]\nname = \"full\"\nask = \"Try it.\"\n"
    );
    let started_here_and_before = [
        checks(),
        (
            "octo",
            format!(
                "mergelint-verify-start sha={} by=verifier-a",
                "a".repeat(40)
            ),
        ),
        started("verifier-b"),
        (
            "octo",
            format!(
                "mergelint-verify-start sha={} by=verifier-c from=verifier-b",
                "b".repeat(40)
            ),
        ),
    ];
    let asked_deep = json(asked(
        "json-depth",
        Some(&deep),
        &started_here_and_before,
        &["can-merge", "7", "--json"],
    ));
    let started: Vec<(&serde_json::Value, &serde_json::Value, &serde_json::Value)> =
        asked_deep["records"]["started"]
            .as_array()
            .unwrap()
            .iter()
            .map(|record| (&record["kind"], &record["by"], &record["from"]))
            .collect();
    assert_eq!(
        started,
        [
            (
                &serde_json::json!("verify-start"),
                &serde_json::json!("verifier-b"),
                &serde_json::Value::Null
            ),
            (
                &serde_json::json!("verify-start"),
                &serde_json::json!("verifier-c"),
                &serde_json::json!("verifier-b")
            )
        ]
    );
    assert_eq!(
        asked_deep["verify"],
        serde_json::json!({ "depth": "full", "ask": "Try it.", "since": null })
    );
    let unverified = format!("{config}\n[[verify]]\nname = \"none\"\nonly = [\"db/**\"]\n");
    assert_eq!(
        json(asked(
            "json-depth-none",
            Some(&unverified),
            &[checks()],
            &["can-merge", "7", "--json"],
        ))["verify"],
        serde_json::json!({ "depth": "none", "ask": null, "since": null })
    );
    let judged = asked(
        "json-held-judged",
        Some(config),
        &held,
        &["can-merge", "7", "--json"],
    );
    assert_eq!(json(judged)["findings"][0]["held_by"], "verifier-b");
    let strict = "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/records-hold-together\" = \"error\"\n";
    let broken = [
        checks(),
        ("octo", "mergelint-verdict verdict=PASS".to_owned()),
    ];
    let stuck = asked(
        "json-nobody",
        Some(strict),
        &broken,
        &["next", "7", "--as", "verifier", "--json"],
    );
    assert_eq!(
        json(stuck),
        serde_json::json!({
            "answer": "wait",
            "because": "sha is missing in the record \"mergelint-verdict verdict=PASS\""
        })
    );
    let theirs = asked(
        "json-next-author",
        Some(config),
        &[checks()],
        &["next", "7", "--as", "author", "--json"],
    );
    assert_eq!(json(theirs)["answer"], "wait");
    let records = [checks(), ("hubot", verdict("PASS"))];
    let done = asked(
        "json-done",
        Some(config),
        &records,
        &["next", "7", "--json"],
    );
    assert_eq!(json(done), serde_json::json!({ "answer": "done" }));
    let fine = asked(
        "json-can",
        Some(config),
        &records,
        &["can-merge", "7", "--json"],
    );
    assert_eq!(fine.status.code(), Some(0));
    let fine = json(fine);
    assert_eq!(
        (&fine["can_merge"], &fine["findings"]),
        (&serde_json::json!(true), &serde_json::json!([]))
    );
    assert_eq!(
        (
            &fine["records"]["verdict"]["verdict"],
            &fine["records"]["verdict"]["by"]
        ),
        (&serde_json::json!("PASS"), &serde_json::json!("hubot"))
    );
    let warned = [
        checks(),
        ("hubot", verdict("PASS")),
        ("octo", "mergelint-verdict verdict=PASS".to_owned()),
    ];
    let shown = asked(
        "json-warned",
        Some(config),
        &warned,
        &["can-merge", "7", "--json"],
    );
    assert_eq!(shown.status.code(), Some(0));
    let shown = json(shown);
    assert_eq!(
        (
            &shown["can_merge"],
            &shown["findings"][0]["level"],
            &shown["findings"][0]["owed_by"],
            &shown["findings"][0]["action"]
        ),
        (
            &serde_json::json!(true),
            &serde_json::json!("warn"),
            &serde_json::json!("nobody"),
            &serde_json::Value::Null
        )
    );
}

#[test]
fn a_rule_the_repository_names_a_command_for_judges_with_what_the_command_finds() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "rule-command").unwrap();
    let finds = mergelint_fakes::script(
        &folder,
        "finds",
        "/bin/cat > heard.json; printf '%s' '{\"findings\":[{\"message\":\"it does not compile merged\",\"action\":\"fix it on the new base\"}]}'",
    )
    .unwrap();
    let fails =
        mergelint_fakes::script(&folder, "fails", "echo 'no compiler' >&2; exit 3").unwrap();
    let config = |command: &std::path::Path| {
        format!(
            "extends = [\"mergelint/recommended\"]\n\n[rule.\"team/merged\"]\nsummary = \"It compiles merged.\"\nwhen = {{ paths = [\"db/**\"] }}\nrun = \"{}\"\n",
            command.display()
        )
    };
    let records = [checks(), ("hubot", verdict("PASS"))];
    let found = asked_where_prepared(
        "rule-command",
        Some(&config(&finds)),
        &records,
        &["can-merge", "7"],
    );
    assert_eq!(found.status.code(), Some(1));
    assert_eq!(
        text(found.stdout),
        "error  team/merged  it does not compile merged\ncannot merge\n"
    );
    let heard: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder.join("heard.json")).unwrap()).unwrap();
    assert_eq!(
        (
            heard["rule"].as_str(),
            heard["paths"][0].as_str(),
            heard["number"].as_u64(),
            heard["state"].as_str()
        ),
        (
            Some("team/merged"),
            Some("db/migrations/001.sql"),
            Some(7),
            Some("open")
        )
    );
    let failed = asked_where_prepared(
        "rule-command",
        Some(&config(&fails)),
        &records,
        &["can-merge", "7"],
    );
    assert_eq!(
        text(failed.stdout),
        format!(
            "error  team/merged  `{}` could not judge this change: it exited with 3: no compiler\ncannot merge\n",
            fails.display()
        )
    );
}

#[test]
fn a_draft_a_held_pull_request_and_one_stacked_on_another_branch_are_stopped_where_the_rules_are_on()
 {
    let config = "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/not-draft\" = \"error\"\n\"mergelint/not-held\" = \"error\"\n\"mergelint/targets-default-branch\" = \"error\"\n";
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "proposed").unwrap();
    github_cli(&folder.join("tools"), &folder).unwrap();
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    let head = "b".repeat(40);
    let mut pull = Pull::at(&head);
    pull.comments = vec![
        comment("hubot", "MEMBER", &checks().1, "00"),
        comment("hubot", "MEMBER", &verdict("PASS"), "01"),
    ];
    pull.draft = true;
    pull.labels = vec!["hold".to_owned(), "ui".to_owned()];
    pull.into = "feature/search".to_owned();
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    let output = at(&folder, &[], &["can-merge", "7"]);
    assert_eq!(
        text(output.stdout),
        "error  mergelint/not-draft  the pull request is still a draft\n\
         error  mergelint/not-held  the change is labelled hold, which holds it\n\
         error  mergelint/targets-default-branch  the pull request merges into feature/search, not the default branch main\n\
         cannot merge\n"
    );
    let mut ready = pull;
    ready.draft = false;
    ready.labels = vec!["ui".to_owned()];
    ready.into = "main".to_owned();
    fs::write(folder.join("graphql.json"), ready.reply()).unwrap();
    assert_eq!(
        text(at(&folder, &[], &["can-merge", "7"]).stdout),
        "can merge\n"
    );
}

#[test]
fn a_closed_or_merged_pull_request_is_not_judged() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "closed").unwrap();
    github_cli(&folder.join("tools"), &folder).unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n",
    )
    .unwrap();
    let mut pull = Pull::at(&"b".repeat(40));
    pull.comments = vec![
        comment("hubot", "MEMBER", &checks().1, "00"),
        comment("hubot", "MEMBER", &verdict("PASS"), "01"),
    ];
    for (state, said) in [
        (
            "MERGED",
            "mergelint: the change 7 is merged already: nothing is left to judge, record or land\n",
        ),
        (
            "CLOSED",
            "mergelint: the change 7 is closed: reopen it to judge, record or land it\n",
        ),
    ] {
        pull.state = state.to_owned();
        fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
        let head = "b".repeat(40);
        let commands: [&[&str]; 7] = [
            &["can-merge", "7"],
            &["next", "7"],
            &["land", "7"],
            &["ready", "7"],
            &["submit", "7", "--by", "worker"],
            &["verify-start", "7", "--by", "verifier"],
            &["verdict", "7", "PASS", "--by", "verifier", "--head", &head],
        ];
        for command in commands {
            let output = at(&folder, &[], command);
            assert_eq!(
                (
                    output.status.code(),
                    text(output.stdout),
                    text(output.stderr)
                ),
                (Some(3), String::new(), said.to_owned()),
                "{command:?} {state}"
            );
        }
        assert!(!folder.join("posted").exists());
        assert!(!folder.join("merged").exists());
    }
    pull.state = "OPEN".to_owned();
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    assert_eq!(
        text(at(&folder, &[], &["can-merge", "7"]).stdout),
        "can merge\n"
    );
}

#[test]
fn a_draft_is_verified_first_and_marked_ready_last_and_never_while_something_is_owed() {
    let config = "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/not-draft\" = \"error\"\n\"mergelint/ci-passes\" = \"error\"\n";
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "ready").unwrap();
    github_cli(&folder.join("tools"), &folder).unwrap();
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    let head = "b".repeat(40);
    let mut pull = Pull::at(&head);
    pull.draft = true;
    pull.comments = vec![comment("hubot", "MEMBER", &checks().1, "00")];
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    let next = text(at(&folder, &[], &["next", "7"]).stdout);
    assert!(next.starts_with("verifier: verify the head"), "{next}");
    let refused = at(&folder, &[], &["ready", "7"]);
    assert_eq!(refused.status.code(), Some(1));
    let said = text(refused.stdout);
    assert!(
        said.ends_with("not marked ready: something above is still owed\n"),
        "{said}"
    );
    assert!(!folder.join("readied").exists());
    pull.comments
        .push(comment("hubot", "MEMBER", &verdict("PASS"), "01"));
    fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
    let next = text(at(&folder, &[], &["next", "7"]).stdout);
    assert!(next.contains("mergelint ready"), "{next}");
    let marked = at(&folder, &[], &["ready", "7"]);
    assert_eq!(
        text(marked.stdout),
        format!("marked ready for review at {head}\n")
    );
    assert_eq!(marked.status.code(), Some(0));
    assert!(
        fs::read_to_string(folder.join("readied"))
            .unwrap()
            .contains("\"id\":\"PR_7\"")
    );
}

#[test]
fn a_rule_whose_command_runs_at_land_is_left_until_then_and_judges_the_change_as_it_lands() {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "rule-at-land").unwrap();
    let finds = mergelint_fakes::script(
        &folder,
        "finds",
        "echo ran >> ran; /bin/cat > /dev/null; printf '%s' '{\"findings\":[{\"message\":\"it does not compile merged\",\"action\":\"fix it on the new base\"}]}'",
    )
    .unwrap();
    let clean = mergelint_fakes::script(
        &folder,
        "clean",
        "echo ran >> ran; /bin/cat > /dev/null; printf '%s' '{\"findings\":[]}'",
    )
    .unwrap();
    let config = |command: &std::path::Path| {
        format!(
            "extends = [\"mergelint/recommended\"]\n\n[rule.\"team/merged\"]\nsummary = \"It compiles merged.\"\nrun = \"{}\"\nat = \"land\"\n",
            command.display()
        )
    };
    fs::write(
        folder.join("merge.json"),
        format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
    )
    .unwrap();
    let records = [checks(), ("hubot", verdict("PASS"))];
    let ran = || {
        fs::read_to_string(folder.join("ran"))
            .map(|log| log.lines().count())
            .unwrap_or(0)
    };
    let judged = asked_where_prepared(
        "rule-at-land",
        Some(&config(&finds)),
        &records,
        &["can-merge", "7"],
    );
    assert_eq!(
        text(judged.stdout),
        format!(
            "warn   team/merged  not judged here: `{}` runs only in `mergelint land` and `mergelint can-merge --at land`\ncan merge\n",
            finds.display()
        )
    );
    assert_eq!(ran(), 0);
    let rehearsed = asked_where_prepared(
        "rule-at-land",
        Some(&config(&finds)),
        &records,
        &["can-merge", "7", "--at", "land"],
    );
    assert_eq!(
        (rehearsed.status.code(), text(rehearsed.stdout)),
        (
            Some(1),
            "error  team/merged  it does not compile merged\ncannot merge\n".to_owned()
        )
    );
    assert!(!folder.join("merged").exists());
    assert_eq!(ran(), 1);
    let refused = asked_where_prepared(
        "rule-at-land",
        Some(&config(&finds)),
        &records,
        &["land", "7"],
    );
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(
        text(refused.stdout),
        "error  team/merged  it does not compile merged\ncannot merge\nnothing was landed\n"
    );
    assert!(!folder.join("merged").exists());
    assert_eq!(ran(), 2);
    let landed = asked_where_prepared(
        "rule-at-land",
        Some(&config(&clean)),
        &records,
        &["land", "7"],
    );
    let said = text(landed.stdout);
    assert!(said.starts_with("landed "), "{said}");
    assert!(folder.join("merged").exists());
    assert_eq!(ran(), 3);
    let elsewhere = asked_where_prepared(
        "rule-at-land",
        Some(&config(&clean)),
        &records,
        &["can-merge", "7", "--at", "merge"],
    );
    assert_eq!(elsewhere.status.code(), Some(2));
}

#[test]
fn a_pull_request_lands_with_its_title_and_description_and_the_records_it_was_judged_by_as_trailers()
 {
    let head = "b".repeat(40);
    let config = "extends = [\"mergelint/recommended\"]\n\n[land]\nmethod = \"squash\"\nmessage = \"pull-request\"\n";
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("land-message");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("merge.json"),
        format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
    )
    .unwrap();
    let landed = asked_where_prepared(
        "land-message",
        Some(config),
        &[checks(), ("hubot", verdict("PASS"))],
        &["land", "7", "--by", "lander"],
    );
    assert_eq!(landed.status.code(), Some(0));
    let asked: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder.join("merged")).unwrap()).unwrap();
    assert_eq!(asked["commit_title"], "fix(list): stop the flicker (#7)");
    assert_eq!(
        asked["commit_message"],
        format!(
            "## Why\nIt flickered.\n\nMergelint-Record: mergelint-checks sha={head} result=pass by=octo\nMergelint-Record: mergelint-verdict sha={head} verdict=PASS by=hubot"
        )
    );
    let records_only = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("land-records");
    let _ = fs::remove_dir_all(&records_only);
    fs::create_dir_all(&records_only).unwrap();
    fs::copy(folder.join("merge.json"), records_only.join("merge.json")).unwrap();
    asked_where_prepared(
        "land-records",
        Some(&config.replace("pull-request", "records")),
        &[checks(), ("hubot", verdict("PASS"))],
        &["land", "7"],
    );
    let asked: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(records_only.join("merged")).unwrap()).unwrap();
    assert!(asked.get("commit_title").is_none(), "{asked}");
    assert_eq!(
        asked["commit_message"],
        format!(
            "Mergelint-Record: mergelint-checks sha={head} result=pass by=octo\nMergelint-Record: mergelint-verdict sha={head} verdict=PASS by=hubot"
        )
    );
}

#[test]
fn trailers_join_those_a_description_ends_in_and_a_rebase_is_sent_no_message() {
    let head = "b".repeat(40);
    let landing = |name: &str, config: &str, body: &str| -> serde_json::Value {
        let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
        github_cli(&folder.join("tools"), &folder).unwrap();
        fs::write(folder.join("mergelint.toml"), config).unwrap();
        fs::write(
            folder.join("merge.json"),
            format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
        )
        .unwrap();
        let mut pull = Pull::at(&head);
        pull.body = body.to_owned();
        pull.comments = vec![
            comment("hubot", "MEMBER", &checks().1, "00"),
            comment("hubot", "MEMBER", &verdict("PASS"), "01"),
        ];
        fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
        let landed = at(&folder, &[], &["land", "7"]);
        assert_eq!(landed.status.code(), Some(0), "{}", text(landed.stderr));
        serde_json::from_str(&fs::read_to_string(folder.join("merged")).unwrap()).unwrap()
    };
    let config = "extends = [\"mergelint/recommended\"]\n\n[land]\nmethod = \"squash\"\nmessage = \"pull-request\"\n";
    let credited = landing(
        "land-co-authored",
        config,
        "It flickered.\n\nCo-authored-by: Ada <ada@example.invalid>\n",
    );
    assert_eq!(
        credited["commit_message"],
        format!(
            "It flickered.\n\nCo-authored-by: Ada <ada@example.invalid>\nMergelint-Record: mergelint-checks sha={head} result=pass by=hubot\nMergelint-Record: mergelint-verdict sha={head} verdict=PASS by=hubot"
        )
    );
    for (name, body) in [
        (
            "land-co-authored-crlf",
            "It flickered.\r\n\r\nCo-authored-by: Ada <ada@example.invalid>\r\n",
        ),
        (
            "land-co-authored-folded",
            "It flickered.\n\nCo-authored-by: Ada\n <ada@example.invalid>\n",
        ),
    ] {
        let message = landing(name, config, body)["commit_message"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            !message.contains("\r") && message.contains(">\nMergelint-Record: "),
            "{message:?}"
        );
    }
    let rebased = landing(
        "land-rebased",
        &config.replace("squash", "rebase"),
        "It flickered.\n",
    );
    assert!(rebased.get("commit_title").is_none(), "{rebased}");
    assert!(rebased.get("commit_message").is_none(), "{rebased}");
}

#[test]
fn a_pull_request_lands_with_the_message_it_is_given_and_the_records_as_trailers() {
    let head = "b".repeat(40);
    let landing_at = |reference: &str, name: &str, config: &str, message: Option<&str>| {
        let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
        github_cli(&folder.join("tools"), &folder).unwrap();
        fs::write(folder.join("mergelint.toml"), config).unwrap();
        fs::write(
            folder.join("merge.json"),
            format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
        )
        .unwrap();
        if let Some(message) = message {
            fs::write(folder.join("message.txt"), message).unwrap();
        }
        let comments = vec![
            comment("hubot", "MEMBER", &checks().1, "00"),
            comment("hubot", "MEMBER", &verdict("PASS"), "01"),
        ];
        let reply = if reference == head {
            let mut commit = Commit::at(&head);
            commit.comments = comments;
            fs::write(folder.join("rest.json"), commit_files(&["src/lib.rs"])).unwrap();
            fs::write(
                folder.join("compare.json"),
                compared(1, &"9".repeat(40), &["src/lib.rs"]),
            )
            .unwrap();
            fs::write(
                folder.join("moved.json"),
                format!("{{\"object\":{{\"sha\":\"{head}\"}}}}"),
            )
            .unwrap();
            commit.reply()
        } else {
            let mut pull = Pull::at(&head);
            pull.comments = comments;
            pull.reply()
        };
        fs::write(folder.join("graphql.json"), reply).unwrap();
        let landed = at(
            &folder,
            &[],
            &["land", reference, "--message-file", "message.txt"],
        );
        let asked = ["merged", "moved"]
            .iter()
            .find_map(|written| fs::read_to_string(folder.join(written)).ok())
            .map(|asked| serde_json::from_str::<serde_json::Value>(&asked).unwrap());
        (landed, asked)
    };
    let landing =
        |name: &str, config: &str, message: Option<&str>| landing_at("7", name, config, message);
    let config = "extends = [\"mergelint/recommended\"]\n\n[land]\nmethod = \"squash\"\n";
    let (landed, asked) = landing(
        "land-given",
        config,
        Some("fix: stop the flicker\r\n\r\n  $ make\r\nIt flickered.\r\n\r\nTeam-Scope: list\r\n"),
    );
    assert_eq!(landed.status.code(), Some(0), "{}", text(landed.stderr));
    let asked = asked.unwrap();
    assert_eq!(asked["commit_title"], "fix: stop the flicker");
    assert_eq!(
        asked["commit_message"],
        format!(
            "  $ make\nIt flickered.\n\nTeam-Scope: list\nMergelint-Record: mergelint-checks sha={head} result=pass by=hubot\nMergelint-Record: mergelint-verdict sha={head} verdict=PASS by=hubot"
        )
    );
    for (name, config, message, said) in [
        (
            "land-given-rebase",
            config.replace("squash", "rebase"),
            Some("fix: stop the flicker\n"),
            "mergelint: [land] method is rebase, which lands the change's commits as they are, so it takes no message\n",
        ),
        (
            "land-given-untitled",
            config.to_owned(),
            Some("\nIt flickered.\n"),
            "mergelint: the message in message.txt cannot be landed with: its first line, the title, is empty\n",
        ),
    ] {
        let (refused, asked) = landing(name, &config, message);
        assert_eq!(
            (refused.status.code(), text(refused.stderr)),
            (Some(3), said.to_owned()),
            "{name}"
        );
        assert!(asked.is_none(), "{name}: nothing is merged");
    }
    let (commit, asked) = landing_at(
        &head,
        "land-given-commit",
        config,
        Some("fix: stop the flicker\n"),
    );
    assert!(
        asked.is_none(),
        "the default branch is not moved: {asked:?}"
    );
    assert_eq!(
        (commit.status.code(), text(commit.stderr)),
        (
            Some(3),
            format!(
                "mergelint: {head} names a commit, which lands by moving the default branch forward to it and keeps its own message, so it takes no message; land it without one, or through a pull request that it heads\n"
            )
        )
    );
    let (missing, asked) = landing("land-given-missing", config, None);
    assert_eq!(missing.status.code(), Some(3));
    let said = text(missing.stderr);
    assert!(
        said.starts_with("mergelint: the message in message.txt could not be read: "),
        "{said}"
    );
    assert!(asked.is_none());
}

#[test]
fn a_pull_request_lands_with_the_message_its_command_prints_from_the_change_as_it_lands() {
    let head = "b".repeat(40);
    let landing = |name: &str, arguments: &[&str]| {
        let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
        github_cli(&folder.join("tools"), &folder).unwrap();
        fs::write(
            folder.join("mergelint.toml"),
            "extends = [\"mergelint/recommended\"]\n\n[land]\nmethod = \"squash\"\n",
        )
        .unwrap();
        fs::write(
            folder.join("merge.json"),
            format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
        )
        .unwrap();
        fs::write(folder.join("message.txt"), "fix: given\n").unwrap();
        let mut pull = Pull::at(&head);
        pull.comments = vec![
            comment("hubot", "MEMBER", &checks().1, "00"),
            comment("hubot", "MEMBER", &verdict("PASS"), "01"),
        ];
        fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
        let path = format!("{}:/usr/bin:/bin", folder.join("tools").display());
        let landed = at(
            &folder,
            &[("PATH", &path)],
            &[&["land", "7"], arguments].concat(),
        );
        let asked = fs::read_to_string(folder.join("merged"))
            .ok()
            .map(|asked| serde_json::from_str::<serde_json::Value>(&asked).unwrap());
        let heard = fs::read_to_string(folder.join("heard.json")).ok();
        (landed, asked, heard)
    };
    let (landed, asked, heard) = landing(
        "land-message-command",
        &[
            "--message-command",
            "cat > heard.json; printf 'fix: stop the flicker\\n\\nOne render.\\n'",
        ],
    );
    assert_eq!(landed.status.code(), Some(0), "{}", text(landed.stderr));
    let asked = asked.unwrap();
    let trailers = format!(
        "Mergelint-Record: mergelint-checks sha={head} result=pass by=hubot\nMergelint-Record: mergelint-verdict sha={head} verdict=PASS by=hubot"
    );
    assert_eq!(asked["commit_title"], "fix: stop the flicker");
    assert_eq!(
        asked["commit_message"],
        format!("One render.\n\n{trailers}")
    );
    let heard: serde_json::Value = serde_json::from_str(&heard.unwrap()).unwrap();
    assert_eq!(heard["head"], head);
    assert_eq!(
        heard["trailers"],
        serde_json::json!(trailers.lines().collect::<Vec<_>>())
    );
    let (failed, asked, _) = landing(
        "land-message-command-fails",
        &["--message-command", "echo broken >&2; exit 4"],
    );
    assert_eq!(
        (failed.status.code(), text(failed.stderr)),
        (
            Some(3),
            "mergelint: the message command gave no message to land with: it exited with 4: broken; nothing was landed\n".to_owned()
        )
    );
    assert!(asked.is_none(), "nothing is merged");
    let (both, asked, _) = landing(
        "land-message-both",
        &["--message-file", "message.txt", "--message-command", "true"],
    );
    assert_eq!(
        (both.status.code(), text(both.stderr)),
        (
            Some(2),
            "mergelint: --message-file and --message-command each give the message; give one\n"
                .to_owned()
        )
    );
    assert!(asked.is_none(), "nothing is merged");
}

#[test]
fn a_pull_request_that_loosens_mergelint_toml_is_left_to_a_person_and_one_that_tightens_it_lands() {
    let head = "b".repeat(40);
    let strict =
        "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/not-draft\" = \"error\"\n";
    let blob = |text: &str| {
        serde_json::json!({ "data": { "repository": { "object": {
            "text": text, "isTruncated": false, "isBinary": false
        } } } })
        .to_string()
    };
    let judged = |name: &str, at_head: Option<&str>, arguments: &[&str]| {
        let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
        github_cli(&folder.join("tools"), &folder).unwrap();
        fs::write(folder.join("mergelint.toml"), strict).unwrap();
        fs::write(folder.join("rules.json"), blob(strict)).unwrap();
        match at_head {
            Some(text) => fs::write(folder.join("rules-at.json"), blob(text)).unwrap(),
            None => fs::write(folder.join("rules-at.json"), "not json").unwrap(),
        }
        fs::write(
            folder.join("merge.json"),
            format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
        )
        .unwrap();
        let mut pull = Pull::at(&head);
        pull.files = vec!["mergelint.toml".to_owned()];
        pull.comments = vec![
            comment("hubot", "MEMBER", &checks().1, "00"),
            comment("hubot", "MEMBER", &verdict("PASS"), "01"),
        ];
        fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
        let output = at(&folder, &[], arguments);
        (folder, output)
    };
    let loose = "extends = [\"mergelint/recommended\"]\n";
    let (_, refused) = judged("rules-loosened", Some(loose), &["can-merge", "7"]);
    assert_eq!(
        text(refused.stdout),
        "error  mergelint/rules-not-loosened  it loosens the rules every change is judged by: it turns mergelint/not-draft off, from error; that is a person's decision, so mergelint does not land it, and a person merges it on the forge\ncannot merge\n"
    );
    let (folder, landing) = judged("rules-loosened-land", Some(loose), &["land", "7"]);
    assert_eq!(landing.status.code(), Some(1));
    assert!(!folder.join("merged").exists());
    let waiting = text(
        judged("rules-loosened-next", Some(loose), &["next", "7"])
            .1
            .stdout,
    );
    assert!(
        waiting.starts_with("wait: it loosens the rules"),
        "{waiting}"
    );
    let tighter = format!("{strict}\"mergelint/not-held\" = \"error\"\n");
    let (folder, landed) = judged("rules-tightened", Some(&tighter), &["land", "7"]);
    assert_eq!(landed.status.code(), Some(0), "{}", text(landed.stdout));
    assert!(folder.join("merged").exists());
    let (_, unread) = judged("rules-unread", None, &["can-merge", "7"]);
    let said = text(unread.stdout);
    assert!(
        said.starts_with("error  mergelint/rules-not-loosened  it loosens the rules every change is judged by: its mergelint.toml could not be read, so whether it loosens the rules is not known: "),
        "{said}"
    );
}

#[test]
fn a_pull_request_that_loosens_mergelint_toml_lands_once_one_of_the_people_approves_its_head() {
    let head = "b".repeat(40);
    let people = "\"mergelint/rules-not-loosened\" = [\"error\", { people = \"alice, bob\" }]\n";
    let strict = format!(
        "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/not-draft\" = \"error\"\n{people}"
    );
    let loose = format!("extends = [\"mergelint/recommended\"]\n\n[rules]\n{people}");
    let blob = |text: &str| {
        serde_json::json!({ "data": { "repository": { "object": {
            "text": text, "isTruncated": false, "isBinary": false
        } } } })
        .to_string()
    };
    let judged = |name: &str, reviews: Vec<serde_json::Value>, arguments: &[&str]| {
        let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
        github_cli(&folder.join("tools"), &folder).unwrap();
        fs::write(folder.join("mergelint.toml"), &strict).unwrap();
        fs::write(folder.join("rules.json"), blob(&strict)).unwrap();
        fs::write(folder.join("rules-at.json"), blob(&loose)).unwrap();
        fs::write(
            folder.join("merge.json"),
            format!("{{\"sha\":\"{}\",\"merged\":true}}", "c".repeat(40)),
        )
        .unwrap();
        let mut pull = Pull::at(&head);
        pull.files = vec!["mergelint.toml".to_owned()];
        pull.comments = vec![
            comment("hubot", "MEMBER", &checks().1, "00"),
            comment("hubot", "MEMBER", &verdict("PASS"), "01"),
        ];
        pull.reviews = reviews;
        fs::write(folder.join("graphql.json"), pull.reply()).unwrap();
        let output = at(&folder, &[], arguments);
        (folder, output)
    };
    let (folder, wanting) = judged(
        "approval-wanting",
        vec![
            review("alice", "CHANGES_REQUESTED", &head),
            review("bob", "APPROVED", &"a".repeat(40)),
            review("mallory", "APPROVED", &head),
        ],
        &["land", "7"],
    );
    assert_eq!(
        text(wanting.stdout),
        format!(
            "error  mergelint/rules-not-loosened  it loosens the rules every change is judged by: it turns mergelint/not-draft off, from error; that is a person's decision, so mergelint lands it only once alice or bob approves it on the forge at {head}, and otherwise a person merges it there\ncannot merge\nnothing was landed\n"
        )
    );
    assert!(!folder.join("merged").exists());
    let (folder, landed) = judged(
        "approval-given",
        vec![review("Bob", "APPROVED", &head)],
        &["land", "7"],
    );
    assert_eq!(landed.status.code(), Some(0), "{}", text(landed.stdout));
    assert!(folder.join("merged").exists());
}
