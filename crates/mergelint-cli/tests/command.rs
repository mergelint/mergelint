use std::process::{Command, Output};

fn mergelint(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn rules_lists_every_plugins_rules_and_presets() {
    let output = mergelint(&["rules"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success());
    assert_eq!(
        text,
        "mergelint/checks-pass-at-head  Every check the change needs passed at its head, recorded all at once or one by one.\n\
         mergelint/ci-passes  Every CI check the forge reports for the change's head passed.\n\
         mergelint/conventional-title  The title is a type, an optional scope and a summary, as in Conventional Commits: `fix(list): stop the flicker`.\n\
         mergelint/lints-not-silenced  No line the change adds silences a linter or a type checker.\n\
         mergelint/not-draft  A pull request still marked as a draft does not merge.\n\
         mergelint/not-held  A change carrying a label that holds it does not merge.\n\
         mergelint/one-behaviour  The description describes one change in behaviour, not several. (asks an oracle)\n\
         mergelint/records-hold-together  Every record on the change can be read.\n\
         mergelint/rules-not-loosened  A change that loosens the rules in mergelint.toml is merged by a person, not landed, unless one of the people named approves it at its head.\n\
         mergelint/small-change  The change touches no more paths than the repository allows.\n\
         mergelint/targets-default-branch  A pull request merges into the default branch.\n\
         mergelint/tests-not-removed  The change takes away no more tests than it adds.\n\
         mergelint/tests-not-skipped  No line the change adds keeps a test from running: skipped, ignored, or focused so that the rest are left out.\n\
         mergelint/up-to-date  The head has every commit of the default branch, or all but as many as the repository allows.\n\
         mergelint/verdict-covers-head  The newest verdict recorded at the change's head passes.\n\
         pstack/author-not-verifier  No verdict at the change's head, and none it builds on, comes from the change's author.\n\
         pstack/description-says-why  The description says why the change is needed. (asks an oracle)\n\
         pstack/pr-body-format  The description is short and its headings are pstack's, in pstack's order.\n\
         preset mergelint/recommended\n\
         preset pstack/recommended\n"
    );
}

#[test]
fn the_version_is_the_packages() {
    let output = mergelint(&["--version"]);
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("mergelint {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn an_unknown_command_prints_the_usage_and_exits_2() {
    for arguments in [
        &[][..],
        &["land"][..],
        &["rules", "extra"][..],
        &["can-merge"][..],
        &["can-merge", "--web"][..],
        &["check", "--fix"][..],
        &["check", "--by", "worker"][..],
        &["check", "--loud"][..],
        &["verdict", "7", "PASS", "--by", "a", "--by", "b"][..],
        &["verdict", "7"][..],
        &["verdict", "7", "PASS", "--by"][..],
        &["submit", "7"][..],
        &["next"][..],
        &["audit", "--limit", "0"][..],
        &["audit", "--limit", "many"][..],
        &["audit", "7"][..],
        &["next", "7", "--as", "reviewer"][..],
        &["verify-start", "7"][..],
        &["land"][..],
        &["land", "7", "8"][..],
        &["land", "7", "--force"][..],
        &["verify-start", "--by", "verifier-a"][..],
        &["verify-start", "7", "--by", "verifier-a", "--force"][..],
        &["next", "7", "--by"][..],
        &["check", "7", "8"][..],
        &["check", "-f"][..],
        &["land", "-x"][..],
        &["check", "7", "--by", "--fresh"][..],
        &["verdict", "7", "PASS", "--by", "--whole"][..],
        &["verdict", "7", "PASS", "--notes", "--by"][..],
        &[
            "check",
            "--replaces",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ][..],
    ] {
        let output = mergelint(arguments);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8(output.stderr)
                .unwrap()
                .starts_with("Usage: mergelint <command>")
        );
    }
}

#[test]
fn help_prints_how_one_command_is_used_and_without_one_every_command() {
    let said = |arguments: &[&str]| {
        let output = mergelint(arguments);
        assert_eq!(output.status.code(), Some(0), "{arguments:?}");
        assert!(output.stderr.is_empty(), "{arguments:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    let can_merge = said(&["can-merge", "--help"]);
    assert!(
        can_merge.starts_with("Usage: mergelint can-merge\n\nA <change> is a pull request"),
        "{can_merge}"
    );
    assert!(can_merge.contains("  can-merge <change> [--json] [--at land]\n"));
    assert!(
        can_merge.ends_with("as land\n                            would, and merges nothing\n")
    );
    assert!(!can_merge.contains("next <change>"));
    for arguments in [
        &["help", "can-merge"][..],
        &["can-merge", "7", "-h"],
        &["--help", "can-merge"],
        &["-h", "can-merge"],
    ] {
        assert_eq!(said(arguments), can_merge, "{arguments:?}");
    }
    let check = said(&["check", "--help"]);
    assert!(check.contains("  check [--only <names>]"));
    assert!(check.contains("  check <change> [--by <name>]"));
    assert!(!check.contains("submit"));
    assert_eq!(
        said(&["doctor", "--help"]),
        "Usage: mergelint doctor\n\n  doctor                    Say what is set up here and what is not: git, mergelint.toml,\n                            the commands it runs, the forge and what you may do there\n"
    );
    for arguments in [&["help"][..], &["--help"], &["-h"]] {
        assert!(said(arguments).starts_with("Usage: mergelint <command>"));
    }
    let unknown = mergelint(&["help", "merge"]);
    assert_eq!(unknown.status.code(), Some(2));
    let config = said(&["help", "config"]);
    assert!(config.starts_with("# mergelint.toml: every key it can hold"));
    assert!(config.contains("\n[[verify]]\n"));
    assert_eq!(said(&["--help", "config"]), config);
}

#[test]
fn a_commit_given_to_an_option_is_named_by_its_full_hash_or_it_is_a_usage_error() {
    let asked = [
        (
            &["check", "7", "--replaces"][..],
            "--replaces takes the full hash of the commit this one replaces",
        ),
        (
            &["verdict", "7", "PASS", "--head"][..],
            "--head takes the full hash of the head that was verified",
        ),
        (
            &["land", "7", "--head"][..],
            "--head takes the full hash of the head to land",
        ),
        (
            &["land", "7", "--onto"][..],
            "--onto takes the full hash of the commit the branch it lands on is at",
        ),
    ];
    for (arguments, says) in asked {
        for commit in ["HEAD~1", "abc1234", "HEAD"] {
            let output = mergelint(&[arguments, &[commit]].concat());
            assert_eq!(output.status.code(), Some(2), "{arguments:?} {commit}");
            assert!(output.stdout.is_empty());
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                format!("mergelint: {says}, not \"{commit}\"\n")
            );
        }
    }
}

#[test]
fn an_empty_argument_is_refused_and_never_taken_for_some_change() {
    for arguments in [
        &["can-merge", ""][..],
        &["next", " "][..],
        &["submit", "", "--by", "worker"][..],
        &["verdict", "", "PASS"][..],
        &["check", ""][..],
    ] {
        let output = mergelint(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "mergelint: an argument is empty; name the change, or use HEAD for the commit checked out here\n"
        );
    }
}

#[test]
fn replaces_goes_with_every_check_and_not_with_only() {
    let output = mergelint(&[
        "check",
        "7",
        "--only",
        "rust",
        "--replaces",
        &"a".repeat(40),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "mergelint: --replaces is recorded with every check, not with --only\n"
    );
}

#[test]
fn skill_prints_the_skill_this_version_was_built_with() {
    let output = mergelint(&["skill"]);
    assert!(output.status.success());
    let skill = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/mergelint.md"),
    )
    .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), skill);
    assert!(skill.contains(&format!("  version: \"{}\"\n", env!("CARGO_PKG_VERSION"))));
}
