#![cfg(unix)]

use mergelint_fakes::{fresh_folder, github_cli, script};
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

#[test]
fn doctor_reads_a_command_as_the_shell_would_and_looks_at_the_oracle_rule_commands_and_the_default_branch()
 {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "doctor-more").unwrap();
    let tools = root.join("tools");
    github_cli(&tools, &root).unwrap();
    let folder = root.join("repository");
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]);
    fs::write(
        folder.join("mergelint.toml"),
        concat!(
            "extends = [\"mergelint/recommended\"]\n\n",
            "[checks.env]\nrun = \"CI=1 true\"\n\n",
            "[checks.quoted]\nrun = \"\\\"true\\\" --x\"\n\n",
            "[checks.shell]\nrun = \"(cd . && true)\"\n\n",
            "[oracle]\nuse = \"jev\"\n\n",
            "[rule.\"team/merged\"]\nsummary = \"It compiles merged.\"\nrun = \"no-such-judge --merged\"\n",
        ),
    )
    .unwrap();
    fs::write(
        root.join("rules.json"),
        "{\"data\":{\"repository\":{\"object\":{\"text\":\"extends = [\",\"isTruncated\":false,\"isBinary\":false}}}}",
    )
    .unwrap();
    let said = text(doctor(&folder, &tools).stdout);
    assert!(!said.contains("[checks."), "{said}");
    for expected in [
        "problem  team/merged runs `no-such-judge`, which is not found here\n",
        "warn     [oracle] is set and TYPESAFE_API_KEY is not, so rules that ask a question warn instead of being judged\n",
        "problem  mergelint.toml on the default branch: ",
    ] {
        assert!(said.contains(expected), "{said}");
    }
    let forged = root.join("forged");
    fs::create_dir_all(&forged).unwrap();
    let forge = script(&root.join("forge"), "forge", "echo '{\"text\":null}'").unwrap();
    fs::write(
        forged.join("mergelint.toml"),
        format!("[forge]\ncommand = \"{}\"\n", forge.display()),
    )
    .unwrap();
    let said = text(doctor(&forged, &tools).stdout);
    assert!(
        said.contains("ok       the forge is the command [forge] names\nwarn     the default branch has no mergelint.toml yet"),
        "{said}"
    );
}
