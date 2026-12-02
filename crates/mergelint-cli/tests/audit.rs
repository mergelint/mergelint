#![cfg(unix)]

use mergelint_fakes::github::{
    Commit, Pull, comment, commit_files, compared, compared_through, landed, line, own,
};
use mergelint_fakes::{fresh_folder, github_cli};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const HERE: &str = "acme/widgets";

fn sha(digit: char) -> String {
    digit.to_string().repeat(40)
}

fn pull(number: u64, title: &str, body: &str, files: usize, changed: u64) -> Value {
    let mut pull = Pull::at(&sha('f'));
    pull.number = number;
    pull.title = title.to_owned();
    pull.body = body.to_owned();
    pull.files = (0..files)
        .map(|index| format!("src/file{index}.rs"))
        .collect();
    pull.changed_files = Some(changed);
    pull.merged_into(HERE)
}

fn folder(name: &str, config: &str) -> (PathBuf, PathBuf) {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let tools = folder.join("tools");
    github_cli(&tools, &folder).unwrap();
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    (folder, tools)
}

fn audit(folder: &Path, tools: &Path, limit: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["audit", "--limit", limit])
        .current_dir(folder)
        .env("PATH", tools)
        .env("GITHUB_REPOSITORY", HERE)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap()
}

#[test]
fn audit_lists_what_reached_the_default_branch_and_counts_what_stops_it() {
    let config = "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/verdict-covers-head\" = \"off\"\n\"mergelint/checks-pass-at-head\" = \"off\"\n\n[rule.\"team/why\"]\nsummary = \"The description says why.\"\nrequire = { heading = \"Why\" }\n\n[rule.\"team/small\"]\nsummary = \"A change names its scope.\"\nrequire = { heading = \"Scope\" }\n";
    let (folder, tools) = folder("audit", config);
    let (a, b, c, d, e) = (sha('a'), sha('b'), sha('c'), sha('d'), sha('e'));
    fs::write(
        folder.join("line.json"),
        line(&[
            (&a, Some(&b)),
            (&b, Some(&c)),
            (&c, Some(&d)),
            (&d, Some(&e)),
            (&e, None),
        ]),
    )
    .unwrap();
    let pulls = [
        (
            &a,
            Some(pull(
                14,
                "feat: add search",
                "## Why\nAsked for.\n## Scope\nSearch.",
                1,
                1,
            )),
        ),
        (&b, None),
        (&c, Some(pull(13, "fix: typo", "## Scope\nDocs.", 1, 1))),
        (&d, Some(pull(12, "chore: bump", "", 1, 1))),
        (
            &e,
            Some(pull(11, "chore: move everything", "## Why\nTidy.", 2, 900)),
        ),
    ];
    let pulls: Vec<(&str, Option<Value>)> = pulls
        .into_iter()
        .map(|(sha, pull)| (sha.as_str(), pull))
        .collect();
    fs::write(folder.join("landed.json"), landed(HERE, &pulls)).unwrap();
    let mut pushed = Commit::at(&b);
    pushed.headline = "docs: fix a link".to_owned();
    pushed.parent = Some(c.clone());
    fs::write(folder.join("own.json"), own(&[&pushed])).unwrap();
    fs::write(folder.join("rest.json"), commit_files(&["README.md"])).unwrap();
    let output = audit(&folder, &tools, "5");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "#14  would pass  feat: add search\n\
         bbbbbbbbbbbb  stopped by team/small, team/why  docs: fix a link (no pull request)\n\
         #13  stopped by team/why  fix: typo\n\
         #12  stopped by team/small, team/why  chore: bump\n\
         #11  not judged: #11 changes 900 files and GitHub listed 2; it cannot be judged from part of its files  chore: move everything\n\
         landed changes judged by today's rules: 5; 3 would be stopped, 1 would pass, 1 could not be judged\n\
         \x20\x20\x203  team/why\n\
         \x20\x20\x202  team/small\n\
         not judged by audit, which cannot tell them for a change already landed: mergelint/rules-not-loosened\n"
    );
}

#[test]
fn a_rule_command_is_told_that_a_change_audit_reads_is_merged() {
    let config = r#"extends = ["mergelint/recommended"]

[rule."team/heard"]
summary = "Hears the change."
run = 'cat >> heard.jsonl && echo >> heard.jsonl && echo "{\"findings\":[]}"'
"#;
    let (folder, tools) = folder("audit-heard", config);
    let (a, b, c) = (sha('a'), sha('b'), sha('c'));
    fs::write(
        folder.join("line.json"),
        line(&[(&a, Some(&b)), (&b, Some(&c)), (&c, None)]),
    )
    .unwrap();
    let pulls = [
        (a.as_str(), Some(pull(14, "feat: add search", "", 1, 1))),
        (b.as_str(), None),
    ];
    fs::write(folder.join("landed.json"), landed(HERE, &pulls)).unwrap();
    let mut pushed = Commit::at(&b);
    pushed.parent = Some(c.clone());
    fs::write(folder.join("own.json"), own(&[&pushed])).unwrap();
    fs::write(folder.join("rest.json"), commit_files(&["README.md"])).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["audit", "--limit", "2"])
        .current_dir(&folder)
        .env("PATH", format!("{}:/bin:/usr/bin", tools.display()))
        .env("GITHUB_REPOSITORY", HERE)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let heard: Vec<(Option<u64>, Option<String>)> = fs::read_to_string(folder.join("heard.jsonl"))
        .unwrap()
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let heard: Value = serde_json::from_str(line).unwrap();
            (
                heard["number"].as_u64(),
                heard["state"].as_str().map(str::to_owned),
            )
        })
        .collect();
    assert_eq!(
        heard,
        [
            (Some(14), Some("merged".to_owned())),
            (None, Some("merged".to_owned()))
        ]
    );
}

#[test]
fn audit_judges_a_change_of_several_commits_without_a_pull_request_as_one() {
    let (folder, tools) = folder("audit-range", "extends = [\"mergelint/recommended\"]\n");
    let (h, m, n, base) = (sha('a'), sha('b'), sha('c'), sha('d'));
    fs::write(
        folder.join("line.json"),
        line(&[
            (&h, Some(&m)),
            (&m, Some(&n)),
            (&n, Some(&base)),
            (&base, None),
        ]),
    )
    .unwrap();
    fs::write(
        folder.join("landed.json"),
        landed(
            HERE,
            &[
                (&h, None),
                (&m, None),
                (&n, None),
                (
                    &base,
                    Some(pull(5, "feat: add search", "## Why\nAsked for.", 1, 1)),
                ),
            ],
        ),
    )
    .unwrap();
    let mut head = Commit::at(&h);
    head.headline = "fix: say which list".to_owned();
    head.parent = Some(m.clone());
    head.comments = vec![
        comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-checks sha={h} result=pass since={base}"),
            "01",
        ),
        comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-verdict sha={h} verdict=PASS by=verifier since={base}"),
            "02",
        ),
    ];
    let mut second = Commit::at(&m);
    second.parent = Some(n.clone());
    let mut first = Commit::at(&n);
    first.parent = Some(base.clone());
    fs::write(folder.join("own.json"), own(&[&head, &second, &first])).unwrap();
    fs::write(folder.join("rest.json"), commit_files(&["src/list.rs"])).unwrap();
    fs::write(
        folder.join("compare.json"),
        compared(3, &base, &["src/list.rs", "src/search.rs"]),
    )
    .unwrap();
    let output = audit(&folder, &tools, "4");
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "aaaaaaaaaaaa  would pass  fix: say which list (no pull request, 3 commits)\n\
         #5  stopped by mergelint/checks-pass-at-head, mergelint/verdict-covers-head  feat: add search\n\
         landed changes judged by today's rules: 2; 1 would be stopped, 1 would pass, 0 could not be judged\n\
         \x20\x20\x201  mergelint/checks-pass-at-head\n\
         \x20\x20\x201  mergelint/verdict-covers-head\n\
         not judged by audit, which cannot tell them for a change already landed: mergelint/rules-not-loosened\n"
    );
    let asked = fs::read_to_string(folder.join("asked")).unwrap();
    assert!(
        asked.contains(&format!(
            "repos/acme/widgets/compare/{base}...{h}?per_page=1&page=1\n"
        )),
        "{asked}"
    );
}

#[test]
fn audit_follows_a_verdict_that_builds_on_one_at_an_earlier_commit_of_the_change() {
    let depths =
        "[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\n\n[[verify]]\nname = \"full\"\n";
    let building = format!(
        "extends = [\"mergelint/recommended\"]\n\n[records]\nreverify = \"since-last-verdict\"\n\n{depths}"
    );
    let whole_only = format!("extends = [\"mergelint/recommended\"]\n\n{depths}");
    for (name, config, judged, listed) in [
        ("audit-builds", building, "would pass", 100),
        (
            "audit-builds-off",
            whole_only,
            "stopped by mergelint/verdict-covers-head",
            1,
        ),
    ] {
        let (folder, tools) = folder(name, &config);
        let (h, m, base) = (sha('a'), sha('b'), sha('d'));
        fs::write(
            folder.join("line.json"),
            line(&[(&h, Some(&m)), (&m, Some(&base)), (&base, None)]),
        )
        .unwrap();
        fs::write(
            folder.join("landed.json"),
            landed(
                HERE,
                &[
                    (&h, None),
                    (&m, None),
                    (
                        &base,
                        Some(pull(5, "feat: add search", "## Why\nAsked for.", 1, 1)),
                    ),
                ],
            ),
        )
        .unwrap();
        let mut head = Commit::at(&h);
        head.headline = "fix: say which list".to_owned();
        head.parent = Some(m.clone());
        head.comments = vec![
            comment(
                "hubot",
                "MEMBER",
                &format!("mergelint-checks sha={h} result=pass since={base}"),
                "11",
            ),
            comment(
                "hubot",
                "MEMBER",
                &format!(
                    "mergelint-verdict sha={h} verdict=PASS by=verifier since={base} depth=full after={m}"
                ),
                "12",
            ),
        ];
        let mut earlier = Commit::at(&m);
        earlier.parent = Some(base.clone());
        earlier.comments = vec![comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-verdict sha={m} verdict=FAIL by=verifier since={base} depth=full"),
            "01",
        )];
        fs::write(folder.join("own.json"), own(&[&head, &earlier])).unwrap();
        fs::write(folder.join("before.json"), own(&[&earlier])).unwrap();
        fs::write(folder.join("rest.json"), commit_files(&["src/list.rs"])).unwrap();
        fs::write(
            folder.join("compare.json"),
            compared_through(&base, &[&m, &h], &["src/list.rs"]),
        )
        .unwrap();
        let output = audit(&folder, &tools, "3");
        assert_eq!(String::from_utf8(output.stderr).unwrap(), "", "{name}");
        let said = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            said.lines().next(),
            Some(
                format!("aaaaaaaaaaaa  {judged}  fix: say which list (no pull request, 2 commits)")
                    .as_str()
            ),
            "{name}: {said}"
        );
        let asked = fs::read_to_string(folder.join("asked")).unwrap();
        assert!(
            asked.contains(&format!(
                "repos/acme/widgets/compare/{base}...{h}?per_page={listed}&page=1\n"
            )),
            "{name}: {asked}"
        );
    }
}

#[test]
fn stats_says_how_the_changes_that_reached_the_default_branch_went() {
    let (folder, tools) = folder("stats", "extends = [\"mergelint/recommended\"]\n");
    let (a, c, head) = (sha('a'), sha('c'), sha('f'));
    fs::write(
        folder.join("line.json"),
        line(&[(&a, Some(&c)), (&c, None)]),
    )
    .unwrap();
    let record =
        |line: String, at: &str| comment("octo", "OWNER", &format!("<!--\n{line}\n-->"), at);
    let mut first = Pull::at(&head);
    first.number = 14;
    first.title = "feat: add search".to_owned();
    first.files = vec!["docs/a.md".to_owned(), "src/x.rs".to_owned()];
    first.comments = vec![
        record(
            format!("mergelint-checks sha={head} result=fail check=test ms=125000"),
            "00",
        ),
        record(
            format!("mergelint-checks sha={head} result=pass check=test ms=100000"),
            "01",
        ),
        record(format!("mergelint-checks sha={head} result=pass"), "02"),
        record(
            format!("mergelint-verdict sha={head} verdict=FAIL by=v"),
            "05",
        ),
        record(
            format!("mergelint-verdict sha={head} verdict=PASS by=v depth=standard after={c}"),
            "20",
        ),
        record(format!("mergelint-landed sha={head} as={a}"), "21"),
    ];
    let mut second = Pull::at(&head);
    second.number = 13;
    second.title = "docs: fix a link".to_owned();
    second.files = vec!["docs/a.md".to_owned()];
    second.comments = vec![
        record(
            format!("mergelint-checks sha={head} result=pass check=test ms=95000"),
            "00",
        ),
        record(format!("mergelint-checks sha={head} result=pass"), "00"),
        record(
            format!("mergelint-verdict sha={head} verdict=PASS by=v"),
            "03",
        ),
    ];
    second.merged_at = Some("2026-11-27T10:10:00Z".to_owned());
    let pulls = [
        (a.as_str(), Some(first.merged_into(HERE))),
        (c.as_str(), Some(second.merged_into(HERE))),
    ];
    fs::write(folder.join("landed.json"), landed(HERE, &pulls)).unwrap();
    let run = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .args(arguments)
            .current_dir(&folder)
            .env("PATH", &tools)
            .env("GITHUB_REPOSITORY", HERE)
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .output()
            .unwrap()
    };
    let output = run(&["stats", "--limit", "2"]);
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "changes that reached the default branch: 2\n\
         failed verification before landing: 1 of 2\n\
         carried across a rebase: 0 of 2\n\
         from the first checks to landing: median 15m, longest 21m, of 2\n\
         from the first checks to the passing verdict: median 11m, longest 20m, of 2\n\
         from the passing verdict to landing: median 4m, longest 7m, of 2\n\
         time the checks of a change took: median 2m, longest 3m, of 2\n\
         landed at the depth: no depth named 1, standard 1\n\
         touched by a quarter of them or more:\n\
         \x20\x202  docs/a.md\n\
         time the checks took, where it was recorded:\n\
         \x20\x20test  3 runs, median 1m 40s, 90% under 2m 05s, slowest 2m 05s, 5m 20s in all; failed once\n\
         verdicts that verified only what changed since an earlier one: 1 of 3\n\
         failed verification first:\n\
         \x20\x20#14  1 FAIL of 2 verdicts, 21m to land  feat: add search\n"
    );
    let json: Value =
        serde_json::from_slice(&run(&["stats", "--limit", "2", "--json"]).stdout).unwrap();
    assert_eq!(
        (
            &json["changes"],
            &json["failed_first"],
            &json["spans"]["to_land"]["median"]
        ),
        (&Value::from(2), &Value::from(1), &Value::from(930))
    );
    assert_eq!(json["rounds"][0]["depth"], "standard");
    assert_eq!(json["hotspots"][0]["path"], "docs/a.md");
    assert_eq!(
        json["checks"],
        serde_json::json!([{
            "check": "test",
            "runs": 3,
            "total_ms": 320000,
            "median_ms": 100000,
            "ninetieth_ms": 125000,
            "slowest_ms": 125000,
            "failed": 1,
            "changes_failed": 1,
            "unproven": false
        }])
    );
    assert_eq!(
        (&json["verdicts"], &json["built_on"]),
        (&Value::from(3), &Value::from(1))
    );
    for refused in ["0", "201", "many"] {
        assert_eq!(
            run(&["stats", "--limit", refused]).status.code(),
            Some(2),
            "{refused}"
        );
    }
}

fn three_landed(name: &str, config: &str) -> (PathBuf, PathBuf) {
    let (folder, tools) = folder(name, config);
    let (a, b, c, head) = (sha('a'), sha('b'), sha('c'), sha('f'));
    fs::write(
        folder.join("line.json"),
        line(&[(&a, Some(&b)), (&b, Some(&c)), (&c, None)]),
    )
    .unwrap();
    let record =
        |line: String, at: &str| comment("octo", "OWNER", &format!("<!--\n{line}\n-->"), at);
    let landing = |number: u64, title: &str, failed: bool| {
        let mut pull = Pull::at(&head);
        pull.number = number;
        pull.title = title.to_owned();
        pull.comments = vec![
            record(
                format!("mergelint-checks sha={head} result=pass check=test ms=90000"),
                "00",
            ),
            record(format!("mergelint-checks sha={head} result=pass"), "01"),
        ];
        if failed {
            pull.comments.push(record(
                format!("mergelint-verdict sha={head} verdict=FAIL by=v"),
                "05",
            ));
        }
        pull.comments.push(record(
            format!("mergelint-verdict sha={head} verdict=PASS by=v"),
            "10",
        ));
        pull.comments.push(record(
            format!("mergelint-landed sha={head} as={head}"),
            "20",
        ));
        pull.merged_into(HERE)
    };
    let mut reply: Value = serde_json::from_str(&landed(
        HERE,
        &[
            (&a, Some(landing(3, "Revert \"feat: c\"", false))),
            (&b, Some(landing(2, "feat: b", true))),
            (&c, Some(landing(1, "feat: c", true))),
        ],
    ))
    .unwrap();
    reply["data"]["repository"]["c0"]["statusCheckRollup"] = json!({ "state": "FAILURE" });
    reply["data"]["repository"]["c2"]["statusCheckRollup"] = json!({ "state": "SUCCESS" });
    fs::write(folder.join("landed.json"), reply.to_string()).unwrap();
    (folder, tools)
}

fn stats_in(folder: &Path, tools: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .arg("stats")
        .args(arguments)
        .current_dir(folder)
        .env("PATH", tools)
        .env("GITHUB_REPOSITORY", HERE)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap()
}

#[test]
fn stats_splits_the_changes_at_a_commit_and_counts_reverts_and_ci_that_failed_after_landing() {
    let (folder, tools) = three_landed("stats-compare", "extends = [\"mergelint/recommended\"]\n");
    let plain = String::from_utf8(stats_in(&folder, &tools, &[]).stdout).unwrap();
    assert!(plain.contains("reverts among them: 1\n"), "{plain}");
    assert!(
        plain.contains("landed commits that failed CI: 1 of the 2 CI reported on\n"),
        "{plain}"
    );
    assert!(
        plain.contains("time the checks of a change took: median 1m, longest 1m, of 3\n"),
        "{plain}"
    );
    let split = stats_in(&folder, &tools, &["--compare", "bbbbbbb"]);
    assert_eq!(split.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(split.stdout).unwrap(),
        "split at bbbbbbbbbbbb: 1 change landed before it, 1 change after it\n\
         failed verification before landing: 1 of 1, then 0 of 1\n\
         from the first checks to landing: median 20m, then median 20m\n\
         from the first checks to the passing verdict: median 10m, then median 10m\n\
         from the passing verdict to landing: median 10m, then median 10m\n\
         time the checks of a change took: median 1m, then median 1m\n\
         verdicts that verified only what changed since an earlier one: 0 of 2, then 0 of 1\n\
         reverts: 0, then 1\n\
         landed commits that failed CI: 0 of 1, then 1 of 1\n\
         checks that never failed in ten runs or more: 0, then 0\n"
    );
    let json: Value =
        serde_json::from_slice(&stats_in(&folder, &tools, &["--compare", "#2", "--json"]).stdout)
            .unwrap();
    assert_eq!(json["compared_at"], sha('b'));
    assert_eq!(
        (&json["before"]["changes"], &json["after"]["reverts"]),
        (&json!(1), &json!(1))
    );
    let missing = stats_in(&folder, &tools, &["--compare", "1234567"]);
    assert_eq!(missing.status.code(), Some(3));
    let by_head = stats_in(&folder, &tools, &["--compare", "fffffff"]);
    assert_eq!(
        String::from_utf8(by_head.stderr).unwrap(),
        "mergelint: fffffff names more than one of the changes read; give more of the commit's hash\n",
        "the head of each change is searched too, and all three share it"
    );
    let every: Value =
        serde_json::from_slice(&stats_in(&folder, &tools, &["--json"]).stdout).unwrap();
    assert_eq!(
        (
            &every["reverts"],
            &every["red_after_landing"],
            &every["ci_known"]
        ),
        (&json!(1), &json!(1), &json!(2))
    );
    assert_eq!(
        (
            &every["rounds"][0]["checks"],
            &every["rounds"][0]["revert"],
            &every["rounds"][0]["red_after_landing"],
            &every["rounds"][0]["landed_as"],
            &every["rounds"][1]["red_after_landing"],
        ),
        (
            &json!(90),
            &json!(true),
            &json!(true),
            &json!(sha('a')),
            &Value::Null
        )
    );
    assert_eq!(
        stats_in(&folder, &tools, &["--compare", "#2", "--check"])
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn stats_check_weighs_the_changes_against_the_budget_and_fails_when_one_line_is_over() {
    let budget = "extends = [\"mergelint/recommended\"]\n\n[budget]\nfailed_first_percent = 50\ncheck_minutes = 1\nreverts = 1\nred_after_landing = 0\n";
    let (folder, tools) = three_landed("stats-budget", budget);
    let checked = stats_in(&folder, &tools, &["--check"]);
    assert_eq!(
        String::from_utf8(checked.stdout).unwrap(),
        "over  failed verification before landing: 66% (2 of 3), at most 50%\n\
         over  median time the checks of a change took: 1m 30s, at most 1m 00s\n\
         ok    reverts: 1, at most 1\n\
         over  changes whose landed commit failed CI: 1, at most 0\n\
         3 over budget\n"
    );
    assert_eq!(checked.status.code(), Some(1));
    let json: Value =
        serde_json::from_slice(&stats_in(&folder, &tools, &["--check", "--json"]).stdout).unwrap();
    assert_eq!(json["within_budget"], false);
    assert_eq!(json["budget"][0]["spent"], json!({ "part": 2, "whole": 3 }));
    assert_eq!(json["budget"][1]["spent"], json!({ "seconds": 90 }));
    assert_eq!(
        json["budget"][2],
        json!({ "what": "reverts", "spent": { "count": 1 }, "allowed": { "count": 1 }, "over": false })
    );
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n\n[budget]\nreverts = 1\n",
    )
    .unwrap();
    let within = stats_in(&folder, &tools, &["--check"]);
    assert_eq!(
        String::from_utf8(within.stdout).unwrap(),
        "ok    reverts: 1, at most 1\nwithin budget\n"
    );
    assert_eq!(within.status.code(), Some(0));
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n",
    )
    .unwrap();
    let unbudgeted = stats_in(&folder, &tools, &["--check"]);
    assert_eq!(unbudgeted.status.code(), Some(3));
    assert_eq!(
        String::from_utf8(unbudgeted.stderr).unwrap(),
        "mergelint: mergelint.toml has no [budget] to weigh the changes against\n"
    );
}
