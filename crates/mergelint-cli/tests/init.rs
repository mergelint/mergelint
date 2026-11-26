use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn mergelint(folder: &PathBuf, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(arguments)
        .current_dir(folder)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn init_writes_a_file_with_the_presets_and_checks_it_was_given() {
    let folder = folder("init-given");
    let output = mergelint(
        &folder,
        &[
            "init",
            "--extends",
            "mergelint/recommended",
            "--extends",
            "pstack/recommended",
            "--check",
            "test=cargo test --workspace",
            "--check",
            "lint=cargo clippy -- -D warnings",
        ],
    );
    assert_eq!(
        text(output.stdout),
        "wrote mergelint.toml: extends mergelint/recommended, pstack/recommended; checks: test, lint\n"
    );
    assert_eq!(
        fs::read_to_string(folder.join("mergelint.toml")).unwrap(),
        "extends = [\"mergelint/recommended\", \"pstack/recommended\"]\n\n[checks.test]\nrun = \"cargo test --workspace\"\n\n[checks.lint]\nrun = \"cargo clippy -- -D warnings\"\n"
    );
}

#[test]
fn init_without_a_check_writes_one_that_fails_until_it_is_replaced() {
    let folder = folder("init-bare");
    let output = mergelint(&folder, &["init"]);
    assert_eq!(
        text(output.stdout),
        "wrote mergelint.toml: extends mergelint/recommended; checks: test\nthe check is a placeholder that fails; put the command that runs your tests in its place\n"
    );
    let checked = mergelint(&folder, &["check"]);
    assert_eq!(checked.status.code(), Some(1));
    let shown = text(checked.stdout);
    assert!(
        shown.contains("replace this with the command that runs your tests"),
        "{shown}"
    );
}

#[test]
fn init_never_replaces_a_file_that_is_already_there() {
    let folder = folder("init-existing");
    fs::write(folder.join("mergelint.toml"), "extends = []\n").unwrap();
    let output = mergelint(&folder, &["init", "--check", "test=true"]);
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint.toml is already here; edit it instead\n"
    );
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        fs::read_to_string(folder.join("mergelint.toml")).unwrap(),
        "extends = []\n"
    );
}

#[test]
fn init_refuses_a_preset_that_does_not_exist_or_a_check_it_cannot_name_and_writes_nothing() {
    let folder = folder("init-refused");
    let unknown = mergelint(&folder, &["init", "--extends", "pstack/strict"]);
    assert_eq!(
        text(unknown.stderr),
        "mergelint: no plugin defines the preset pstack/strict\n"
    );
    let unnamed = mergelint(&folder, &["init", "--check", "Unit Tests=cargo test"]);
    assert_eq!(unnamed.status.code(), Some(3));
    for usage in [
        &["init", "--check"][..],
        &["init", "--check", "test"][..],
        &["init", "now"][..],
    ] {
        assert_eq!(mergelint(&folder, usage).status.code(), Some(2));
    }
    assert!(!folder.join("mergelint.toml").exists());
}
