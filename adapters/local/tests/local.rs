#![cfg(unix)]

use mergelint_adapter_local::Local;
use mergelint_ports::{Checkout, PassCache, Runner};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(folder: &Path, arguments: &[&str]) -> String {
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
    String::from_utf8(output.stdout).unwrap()
}

fn repository(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet"]);
    fs::write(folder.join("tracked.txt"), "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "first"]);
    folder
}

#[test]
fn the_head_is_the_full_hash_of_the_checked_out_commit() {
    let folder = repository("head");
    let expected = git(&folder, &["rev-parse", "HEAD"]);
    assert_eq!(
        Local::new(&folder).head().unwrap().as_str(),
        expected.trim()
    );
}

#[test]
fn a_checkout_is_clean_until_a_file_is_changed_or_added() {
    let folder = repository("clean");
    let local = Local::new(&folder);
    assert!(local.clean().unwrap());
    fs::write(folder.join("untracked.txt"), "new\n").unwrap();
    assert!(!local.clean().unwrap());
    fs::remove_file(folder.join("untracked.txt")).unwrap();
    fs::write(folder.join("tracked.txt"), "two\n").unwrap();
    assert!(!local.clean().unwrap());
}

#[test]
fn a_folder_that_is_not_a_checkout_is_an_error() {
    let folder = PathBuf::from("/");
    let error = Local::new(&folder).head().unwrap_err();
    assert!(
        error.0.starts_with("git rev-parse HEAD failed in /"),
        "{error}"
    );
}

#[test]
fn a_command_runs_in_the_folder_and_its_exit_decides() {
    let folder = repository("runs");
    let local = Local::new(&folder);
    let listed = local.run("ls tracked.txt").unwrap();
    assert!(listed.passed);
    assert_eq!(listed.output, "tracked.txt\n");
    let failed = local.run("echo to-out; echo to-err >&2; exit 3").unwrap();
    assert!(!failed.passed);
    assert_eq!(failed.output, "to-out\nto-err\n");
}

#[test]
fn a_command_that_waits_for_input_gets_none() {
    let folder = repository("input");
    let read = Local::new(&folder)
        .run("read line; echo \"got:$line\"")
        .unwrap();
    assert_eq!(read.output, "got:\n");
}

#[test]
fn the_tree_names_the_files_as_they_are_and_is_the_commits_tree_once_committed() {
    let folder = repository("tree");
    let local = Local::new(&folder);
    let committed = local.tree().unwrap();
    assert_eq!(
        committed,
        git(&folder, &["rev-parse", "HEAD^{tree}"]).trim()
    );
    fs::write(folder.join("tracked.txt"), "two\n").unwrap();
    fs::write(folder.join("untracked.txt"), "new\n").unwrap();
    let working = local.tree().unwrap();
    assert_ne!(working, committed);
    assert_eq!(local.tree().unwrap(), working);
    assert_eq!(git(&folder, &["status", "--porcelain"]).lines().count(), 2);
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "second"]);
    assert_eq!(local.tree().unwrap(), working);
    assert!(local.clean().unwrap());
}

#[test]
fn a_remembered_pass_is_for_one_tree_one_check_and_one_command() {
    let folder = repository("remembers");
    let local = Local::new(&folder);
    let tree = local.tree().unwrap();
    assert!(!local.passed(&tree, "test", "cargo test"));
    local.remember(&tree, "test", "cargo test");
    assert!(Local::new(&folder).passed(&tree, "test", "cargo test"));
    assert!(!local.passed(&tree, "test", "cargo test --all"));
    assert!(!local.passed(&tree, "lint", "cargo test"));
    assert!(!local.passed(&"0".repeat(40), "test", "cargo test"));
    assert!(local.clean().unwrap());
}

#[test]
fn a_name_that_is_not_plain_is_never_remembered() {
    let folder = repository("unsafe-name");
    let local = Local::new(&folder);
    let tree = local.tree().unwrap();
    local.remember(&tree, "../escape", "true");
    assert!(!local.passed(&tree, "../escape", "true"));
    assert!(!folder.join(".git/mergelint/passed/escape").exists());
}

#[test]
fn a_turn_is_held_alone_until_it_is_dropped_and_leaves_the_checkout_clean() {
    let folder = repository("turn");
    let local = Local::new(&folder);
    let tree = local.tree().unwrap();
    let turn = local.turn(&tree, "test");
    let held = folder
        .join(".git/mergelint/passed")
        .join(&tree)
        .join("test.running");
    let probe = fs::File::open(&held).unwrap();
    assert!(matches!(
        probe.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    let other = local.turn(&tree, "lint");
    drop(other);
    assert!(local.clean().unwrap());
    drop(turn);
    assert!(probe.try_lock().is_ok());
    drop(local.turn("not a tree", "test"));
}

#[test]
fn a_change_git_was_told_to_overlook_still_makes_the_checkout_unclean() {
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        let folder = repository(&format!("overlooked{mark}"));
        let local = Local::new(&folder);
        fs::write(folder.join("with space.txt"), "one\n").unwrap();
        git(&folder, &["add", "."]);
        git(&folder, &["commit", "--quiet", "--message", "second"]);
        git(
            &folder,
            &["update-index", mark, "tracked.txt", "with space.txt"],
        );
        assert!(local.clean().unwrap(), "{mark}: marked and unchanged");
        fs::write(folder.join("with space.txt"), "two\n").unwrap();
        assert_eq!(git(&folder, &["status", "--porcelain"]), "", "{mark}");
        assert!(!local.clean().unwrap(), "{mark}: marked and changed");
        fs::write(folder.join("with space.txt"), "one\n").unwrap();
        fs::remove_file(folder.join("tracked.txt")).unwrap();
        assert!(local.clean().unwrap(), "{mark}: marked and not checked out");
    }
}
