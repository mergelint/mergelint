#![cfg(unix)]

use mergelint_fakes::{fresh_folder, github_cli, http, script};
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
            "ok       mergelint.toml: 4 rules on, 1 check",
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
            "[checks.flags]\nrun = \"RUSTFLAGS=\\\"-D warnings\\\" true\"\n\n",
            "[checks.quoted]\nrun = \"\\\"true\\\" --x\"\n\n",
            "[checks.shell]\nrun = \"(cd . && true)\"\n\n",
            "[checks.spaced]\nrun = \"\\\"tools here/judge\\\" --all\"\n\n",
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
    script(&folder.join("tools here"), "judge", "true").unwrap();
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
    mergelint_fakes::landed(&forged).unwrap();
    let said = text(doctor(&forged, &tools).stdout);
    assert!(
        said.contains("ok       the forge is the command [forge] names\nwarn     the default branch has no mergelint.toml yet"),
        "{said}"
    );
    assert!(
        !said.contains("that command is the one mergelint.toml here names"),
        "{said}"
    );
    let first = root.join("first");
    fs::create_dir_all(&first).unwrap();
    fs::write(first.join("README.md"), "# widgets\n").unwrap();
    mergelint_fakes::landed(&first).unwrap();
    fs::write(
        first.join("mergelint.toml"),
        format!("[forge]\ncommand = \"{}\"\n", forge.display()),
    )
    .unwrap();
    let said = text(doctor(&first, &tools).stdout);
    assert!(
        said.contains("ok       the forge is the command [forge] names\nwarn     that command is the one mergelint.toml here names, since git shows no mergelint.toml on the default branch (refs/remotes/origin/HEAD); until one lands there, any checkout's own command runs, so check no one else's change here, and run `git fetch` if the default branch has one\n"),
        "{said}"
    );
}

#[test]
fn doctor_names_an_oracle_this_build_lacks_a_missing_github_cli_and_says_when_a_token_reaches_github()
 {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "doctor-reach").unwrap();
    let folder = root.join("repository");
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]);
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n\n[oracle]\nuse = \"delphi\"\n",
    )
    .unwrap();
    let only = root.join("only-git-and-sh");
    fs::create_dir_all(&only).unwrap();
    for program in ["git", "sh"] {
        let found = Command::new("sh")
            .args(["-c", &format!("command -v {program}")])
            .output()
            .unwrap();
        let at = String::from_utf8(found.stdout).unwrap();
        std::os::unix::fs::symlink(at.trim(), only.join(program)).unwrap();
    }
    let bare = |environment: &[(&str, &str)]| {
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .arg("doctor")
            .current_dir(&folder)
            .env("PATH", &only)
            .env("GITHUB_REPOSITORY", "acme/widgets")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_API_URL")
            .env_remove("GITHUB_GRAPHQL_URL")
            .envs(environment.iter().copied())
            .output()
            .unwrap()
    };
    let said = text(bare(&[]).stdout);
    for expected in [
        "problem  [oracle] uses delphi, and the only oracle in this build is jev\n",
        "problem  neither GITHUB_TOKEN nor GH_TOKEN is set and the GitHub CLI (gh) is not installed, so GitHub cannot be reached\n",
    ] {
        assert!(said.contains(expected), "{said}");
    }
    let (url, heard) = http(vec![
        (
            "200 OK",
            "{\"data\":{\"repository\":{\"object\":null}}}".to_owned(),
        ),
        (
            "200 OK",
            "{\"data\":{\"repository\":{\"viewerPermission\":\"MAINTAIN\"}}}".to_owned(),
        ),
    ])
    .unwrap();
    let said = text(bare(&[("GITHUB_TOKEN", "t0ken"), ("GITHUB_API_URL", &url)]).stdout);
    for expected in [
        "ok       GitHub is reached with the token in GITHUB_TOKEN or GH_TOKEN, for acme/widgets\n",
        "ok       you may write to acme/widgets, so records and landings are yours to make\n",
    ] {
        assert!(said.contains(expected), "{said}");
    }
    assert_eq!(heard.join().unwrap().len(), 2);
}

#[test]
fn doctor_warns_when_the_account_it_reaches_github_as_may_approve_what_a_person_decides() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "doctor-people").unwrap();
    let tools = root.join("tools");
    github_cli(&tools, &root).unwrap();
    let folder = root.join("repository");
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]);
    fs::write(
        folder.join("mergelint.toml"),
        concat!(
            "extends = [\"mergelint/recommended\"]\n\n[rules]\n\"mergelint/rules-not-loosened\" = [\"error\", { people = \"alice, Octo\" }]\n",
            "\"mergelint/tests-not-skipped\" = [\"warn\", { people = \"octo\" }]\n",
            "\"mergelint/lints-not-silenced\" = [\"off\", { people = \"octo\" }]\n\"team/silenced-by-a-person\" = \"off\"\n\n",
            "[rule.\"team/off-by-its-level\"]\nsummary = \"A person approves it.\"\nlevel = \"off\"\nrequire = { approval = [\"octo\"] }\n\n",
            "[rule.\"team/silenced-by-a-person\"]\nsummary = \"A person approves it.\"\nrequire = { approval = [\"octo\"] }\n\n",
            "[rule.\"team/workflows-by-a-person\"]\nsummary = \"A person approves a change to the workflows.\"\n",
            "when = { paths = [\".github/workflows/**\"] }\nrequire = { approval = [\"OCTO\", \"octo\"] }\n",
        ),
    )
    .unwrap();
    let said = |login: &str| {
        fs::write(
            root.join("permission.json"),
            format!("{{\"data\":{{\"viewer\":{{\"login\":\"{login}\"}},\"repository\":{{\"viewerPermission\":\"ADMIN\"}}}}}}"),
        )
        .unwrap();
        text(doctor(&folder, &tools).stdout)
    };
    let warned = said("octo");
    let lands = |rule: &str| {
        format!(
            "warn     octo, the account GitHub is reached as here, is one of the people whose approval lands a change {rule} keeps for a person to decide; an agent that runs mergelint with it can approve as a person, so give agents an account of their own\n"
        )
    };
    for rule in [
        "mergelint/rules-not-loosened",
        "mergelint/tests-not-skipped",
        "team/workflows-by-a-person",
    ] {
        assert_eq!(warned.matches(&lands(rule)).count(), 1, "{rule}: {warned}");
    }
    for off in [
        "mergelint/lints-not-silenced",
        "team/off-by-its-level",
        "team/silenced-by-a-person",
    ] {
        assert!(
            !warned.contains(off),
            "a rule that is off lands nothing: {warned}"
        );
    }
    assert!(!said("worker-bot").contains("is one of the people"));
}
