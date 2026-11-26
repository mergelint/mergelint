#![cfg(unix)]

use mergelint_fakes::github::{Pull, listed};
use mergelint_fakes::github_cli;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn pull(number: u64, title: &str, body: &str, files: usize, changed: u64) -> Value {
    let mut pull = Pull::at(&"b".repeat(40));
    pull.number = number;
    pull.title = title.to_owned();
    pull.body = body.to_owned();
    pull.files = (0..files)
        .map(|index| format!("src/file{index}.rs"))
        .collect();
    pull.changed_files = Some(changed);
    pull.node()
}

#[test]
fn audit_lists_each_merged_pull_request_and_counts_what_stops_them() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("audit");
    let tools = folder.join("tools");
    github_cli(&tools, &folder).unwrap();
    let config = "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/verdict-covers-head\" = \"off\"\n\"mergelint/checks-pass-at-head\" = \"off\"\n\n[rule.\"team/why\"]\nsummary = \"The description says why.\"\nrequire = { heading = \"Why\" }\n\n[rule.\"team/small\"]\nsummary = \"A change names its scope.\"\nrequire = { heading = \"Scope\" }\n";
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    let merged = listed(
        vec![
            pull(
                14,
                "feat: add search",
                "## Why\nAsked for.\n## Scope\nSearch.",
                1,
                1,
            ),
            pull(13, "fix: typo", "## Scope\nDocs.", 1, 1),
            pull(12, "chore: bump", "", 1, 1),
            pull(11, "chore: move everything", "## Why\nTidy.", 2, 900),
        ],
        None,
    );
    fs::write(folder.join("graphql.json"), merged).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["audit", "--limit", "4"])
        .current_dir(&folder)
        .env("PATH", &tools)
        .env("GITHUB_REPOSITORY", "acme/widgets")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "#14  would pass  feat: add search\n\
         #13  stopped by team/why  fix: typo\n\
         #12  stopped by team/small, team/why  chore: bump\n\
         #11  not judged: the pull request #11 changes 900 files and GitHub listed 2; it cannot be judged from part of its files  chore: move everything\n\
         4 merged pull requests judged by today's rules: 2 would be stopped, 1 would pass, 1 could not be judged\n\
         \x20\x20\x202  team/why\n\
         \x20\x20\x201  team/small\n"
    );
}
