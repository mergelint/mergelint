#![cfg(unix)]

use mergelint_adapter_local::Local;
use mergelint_ports::{Checkout, Runner};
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
