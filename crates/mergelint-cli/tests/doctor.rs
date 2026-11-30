#![cfg(unix)]

use mergelint_fakes::{fresh_folder, github_cli};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn git(folder: &Path, arguments: &[&str]) {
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
}

fn doctor(folder: &Path, tools: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .arg("doctor")
        .current_dir(folder)
        .env(
            "PATH",
            format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()),
        )
        .env("GITHUB_REPOSITORY", "acme/widgets")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_SERVER_URL")
        .env_remove("TYPESAFE_API_KEY")
        .output()
        .unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn doctor_says_what_is_set_up_and_names_each_thing_to_fix() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "doctor").unwrap();
    let tools = root.join("tools");
    github_cli(&tools, &root).unwrap();
    let folder = root.join("repository");
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]);
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n\n[checks.test]\nrun = \"true\"\n",
    )
    .unwrap();
    git(&folder, &["add", "--all"]);
    git(&folder, &["commit", "--quiet", "--message", "first"]);
    git(&folder, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(
        &folder,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let fine = doctor(&folder, &tools);
    let said = text(fine.stdout);
    let lines: Vec<&str> = said.lines().collect();
    assert!(lines[0].starts_with("ok       git "), "{said}");
    assert_eq!(
        lines[1..],
        [
            "ok       refs/remotes/origin/HEAD names the default branch",
            "ok       mergelint.toml: 3 rules on, 1 check",
            "ok       GitHub is reached through the GitHub CLI, for acme/widgets",
            "warn     the default branch has no mergelint.toml yet, so the one here judges changes until it lands",
            "ok       you may write to acme/widgets, so records and landings are yours to make",
            "nothing to fix",
        ]
    );
    assert_eq!(fine.status.code(), Some(0));
    git(&folder, &["update-ref", "-d", "refs/remotes/origin/HEAD"]);
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n\n[checks.test]\nrun = \"no-such-tool --all\"\n",
    )
    .unwrap();
    fs::write(
        root.join("permission.json"),
        "{\"data\":{\"repository\":{\"viewerPermission\":\"READ\"}}}",
    )
    .unwrap();
    let broken = doctor(&folder, &tools);
    let said = text(broken.stdout);
    for expected in [
        "warn     refs/remotes/origin/HEAD is not set, so `mergelint check` cannot tell what the work touches and runs every check; run `git remote set-head origin --auto`\n",
        "problem  [checks.test] runs `no-such-tool`, which is not found here\n",
        "problem  you may only read acme/widgets; records written from here do not count, and nothing lands\n",
    ] {
        assert!(said.contains(expected), "{said}");
    }
    assert!(said.ends_with("2 problems to fix\n"), "{said}");
    assert_eq!(broken.status.code(), Some(1));
    let empty = root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let lost = text(doctor(&empty, &tools).stdout);
    assert!(
        lost.contains("problem  mergelint.toml could not be read in this directory: "),
        "{lost}"
    );
    assert!(
        lost.contains("; `mergelint init` writes a first one\n"),
        "{lost}"
    );
}
