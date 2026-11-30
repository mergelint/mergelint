#![cfg(unix)]

use mergelint_fakes::{fresh_folder, script};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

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
        "gh",
        &format!(
            "printf '%s\\n' \"$@\" > '{}/asked'\nwhile [ \"$#\" -gt 0 ]; do case \"$1\" in --dir) dir=\"$2\"; shift ;; esac; shift; done\n/bin/cp '{}'/* \"$dir\"/",
            root.display(),
            shelf.display()
        ),
    )
    .unwrap();
}

fn install(root: &Path) -> Output {
    Command::new("sh")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh"))
        .env(
            "PATH",
            format!("{}:/usr/bin:/bin", root.join("tools").display()),
        )
        .env("MERGELINT_INSTALL_DIR", root.join("bin"))
        .env("HOME", root)
        .output()
        .unwrap()
}

#[test]
fn install_puts_the_binary_for_this_machine_in_place_once_its_checksum_holds() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "install").unwrap();
    released(&root, sum);
    let installed = install(&root);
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
    let asked = fs::read_to_string(root.join("asked")).unwrap();
    assert!(
        asked.starts_with(&format!(
            "release\ndownload\n--repo\nmergelint/mergelint\n--pattern\nmergelint-{}\n--pattern\nSHA256SUMS\n",
            target()
        )),
        "{asked}"
    );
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
    let refused = install(&root);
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
