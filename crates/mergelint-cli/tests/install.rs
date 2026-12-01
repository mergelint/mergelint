#![cfg(unix)]

use mergelint_fakes::{fresh_folder, script};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

fn target() -> String {
    let (arch, os) = (std::env::consts::ARCH, std::env::consts::OS);
    match os {
        "macos" => format!("{arch}-apple-darwin"),
        _ => format!("{arch}-unknown-linux-musl"),
    }
}

fn sum(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn released(root: &Path, sums: impl Fn(&[u8]) -> String) {
    let shelf = root.join("release");
    fs::create_dir_all(&shelf).unwrap();
    let binary = fs::read(env!("CARGO_BIN_EXE_mergelint")).unwrap();
    fs::write(shelf.join(format!("mergelint-{}", target())), &binary).unwrap();
    fs::write(
        shelf.join("SHA256SUMS"),
        format!("{}  mergelint-{}\n", sums(&binary), target()),
    )
    .unwrap();
    script(
        &root.join("tools"),
        "curl",
        &format!(
            "printf '%s\\n' \"$@\" >> '{}/fetched'\nwhile [ \"$#\" -gt 0 ]; do case \"$1\" in -o) out=\"$2\"; shift ;; *) url=\"$1\" ;; esac; shift; done\n/bin/cp '{}'/\"${{url##*/}}\" \"$out\"",
            root.display(),
            shelf.display()
        ),
    )
    .unwrap();
    script(
        &root.join("tools"),
        "gh",
        &format!(
            "printf '%s\\n' \"$@\" > '{}/asked'\nwhile [ \"$#\" -gt 0 ]; do case \"$1\" in --dir) dir=\"$2\"; shift ;; esac; shift; done\n/bin/cp '{}'/* \"$dir\"/",
            root.display(),
            shelf.display()
        ),
    )
    .unwrap();
}

fn install(root: &Path) -> Command {
    let mut command = Command::new("sh");
    command
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh"))
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", root.join("tools").display()),
        )
        .env("MERGELINT_INSTALL_DIR", root.join("bin"))
        .env("HOME", root);
    command
}

#[test]
fn install_puts_the_binary_for_this_machine_in_place_once_its_checksum_holds() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "install").unwrap();
    released(&root, sum);
    let installed = install(&root).output().unwrap();
    let said = String::from_utf8(installed.stderr).unwrap();
    assert_eq!(installed.status.code(), Some(0), "{said}");
    assert!(
        said.starts_with(&format!(
            "installed mergelint {} at {}/bin/mergelint\n",
            env!("CARGO_PKG_VERSION"),
            root.display()
        )),
        "{said}"
    );
    assert!(said.contains("is not on your PATH"), "{said}");
    assert!(
        said.contains(&format!(
            "the skill that teaches an agent its commands: {}/bin/mergelint skill\n",
            root.display()
        )),
        "{said}"
    );
    let fetched = fs::read_to_string(root.join("fetched")).unwrap();
    for file in [format!("mergelint-{}", target()), "SHA256SUMS".to_owned()] {
        assert!(
            fetched.contains(&format!(
                "https://github.com/mergelint/mergelint/releases/latest/download/{file}\n"
            )),
            "{fetched}"
        );
    }
    assert!(!root.join("asked").exists());
    let version = Command::new(root.join("bin/mergelint"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(version.stdout).unwrap(),
        format!("mergelint {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn install_refuses_a_download_whose_checksum_differs_and_installs_nothing() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "install-tampered").unwrap();
    released(&root, |_| "0".repeat(64));
    let refused = install(&root).output().unwrap();
    assert_eq!(refused.status.code(), Some(1));
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(
        said.contains(&format!(
            "not {} as SHA256SUMS says; nothing was installed",
            "0".repeat(64)
        )),
        "{said}"
    );
    assert!(!root.join("bin/mergelint").exists());
}

#[test]
fn install_downloads_through_the_github_cli_when_curl_cannot() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "install-through-gh").unwrap();
    released(&root, sum);
    script(&root.join("tools"), "curl", "exit 22").unwrap();
    let installed = install(&root).output().unwrap();
    let said = String::from_utf8(installed.stderr).unwrap();
    assert_eq!(installed.status.code(), Some(0), "{said}");
    let asked = fs::read_to_string(root.join("asked")).unwrap();
    assert!(
        asked.starts_with(&format!(
            "release\ndownload\n--repo\nmergelint/mergelint\n--pattern\nmergelint-{}\n--pattern\nSHA256SUMS\n",
            target()
        )),
        "{asked}"
    );
    assert!(root.join("bin/mergelint").exists());
}

#[test]
fn install_takes_the_release_mergelint_version_names_through_curl_or_the_github_cli() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "install-version").unwrap();
    released(&root, sum);
    let named = || {
        let installed = install(&root)
            .env("MERGELINT_VERSION", "v9.9.9")
            .output()
            .unwrap();
        let said = String::from_utf8(installed.stderr).unwrap();
        assert_eq!(installed.status.code(), Some(0), "{said}");
    };
    named();
    let fetched = fs::read_to_string(root.join("fetched")).unwrap();
    assert!(
        fetched.contains(&format!(
            "https://github.com/mergelint/mergelint/releases/download/v9.9.9/mergelint-{}\n",
            target()
        )),
        "{fetched}"
    );
    script(&root.join("tools"), "curl", "exit 22").unwrap();
    named();
    let asked = fs::read_to_string(root.join("asked")).unwrap();
    assert!(
        asked.starts_with(&format!(
            "release\ndownload\nv9.9.9\n--repo\nmergelint/mergelint\n--pattern\nmergelint-{}\n",
            target()
        )),
        "{asked}"
    );
}

#[test]
fn install_says_whether_curl_failed_or_is_missing_and_what_the_github_cli_did() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "install-without-gh").unwrap();
    let tools = root.join("tools");
    fs::create_dir_all(&tools).unwrap();
    for program in ["uname", "mktemp", "rm"] {
        let found = Command::new("/bin/sh")
            .args(["-c", &format!("command -v {program}")])
            .output()
            .unwrap();
        let at = String::from_utf8(found.stdout).unwrap();
        std::os::unix::fs::symlink(at.trim(), tools.join(program)).unwrap();
    }
    let said_with = |version: &[(&str, &str)]| {
        let output = Command::new("/bin/sh")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh"))
            .env("PATH", &tools)
            .env("MERGELINT_INSTALL_DIR", root.join("bin"))
            .env("HOME", &root)
            .envs(version.iter().copied())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        String::from_utf8(output.stderr).unwrap()
    };
    let said = || said_with(&[]);
    let curl_failed = format!(
        "curl could not download mergelint-{} from https://github.com/mergelint/mergelint/releases/latest/download",
        target()
    );
    let gh_failed = format!(
        "the GitHub CLI could not download mergelint-{} from mergelint/mergelint; for a private repository, log the GitHub CLI in or set GH_TOKEN",
        target()
    );
    assert_eq!(
        said(),
        "mergelint install: curl is not installed, and the GitHub CLI (gh) is not installed\n"
    );
    script(&tools, "curl", "exit 22").unwrap();
    assert_eq!(
        said(),
        format!("mergelint install: {curl_failed}, and the GitHub CLI (gh) is not installed\n")
    );
    script(&tools, "gh", "exit 1").unwrap();
    assert_eq!(
        said(),
        format!("mergelint install: {curl_failed}, and {gh_failed}\n")
    );
    assert_eq!(
        said_with(&[("MERGELINT_VERSION", "v9.9.9")]),
        format!(
            "mergelint install: curl could not download mergelint-{0} from https://github.com/mergelint/mergelint/releases/download/v9.9.9, and the GitHub CLI could not download mergelint-{0} of v9.9.9 from mergelint/mergelint; for a private repository, log the GitHub CLI in or set GH_TOKEN\n",
            target()
        )
    );
    fs::remove_file(tools.join("curl")).unwrap();
    assert_eq!(
        said(),
        format!("mergelint install: curl is not installed, and {gh_failed}\n")
    );
    assert!(!root.join("bin/mergelint").exists());
}
