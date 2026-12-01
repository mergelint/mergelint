#![cfg(unix)]

use mergelint_fakes::{copied_executable, fresh_folder, github_cli, http};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const NEWER: &str = "#!/bin/sh\necho 'mergelint 9.9.9'\n";

fn target() -> String {
    let (arch, os) = (std::env::consts::ARCH, std::env::consts::OS);
    match os {
        "macos" => format!("{arch}-apple-darwin"),
        _ => format!("{arch}-unknown-linux-musl"),
    }
}

fn sum(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn installed(name: &str) -> PathBuf {
    let folder = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let binary = folder.join("mergelint");
    copied_executable(Path::new(env!("CARGO_BIN_EXE_mergelint")), &binary).unwrap();
    binary
}

fn release(tag: &str) -> String {
    format!(
        "{{\"tag_name\":\"{tag}\",\"assets\":[{{\"name\":\"mergelint-{}\",\"id\":11}},{{\"name\":\"SHA256SUMS\",\"id\":12}},{{\"name\":\"install.sh\",\"id\":13}}]}}",
        target()
    )
}

fn run(binary: &Path, url: &str, arguments: &[&str]) -> Output {
    Command::new(binary)
        .args(arguments)
        .env("GITHUB_TOKEN", "t0ken")
        .env("GITHUB_API_URL", url)
        .env("MERGELINT_RELEASES", "acme/mergelint")
        .output()
        .unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn update_installs_the_newest_release_in_place_once_its_checksum_holds_and_it_runs() {
    let binary = installed("update-installs");
    let sums = format!(
        "{}  mergelint-{}\n{}  install.sh\n",
        sum(NEWER),
        target(),
        sum("x")
    );
    let (url, heard) = http(vec![
        ("200 OK", release("v9.9.9")),
        ("200 OK", sums),
        ("200 OK", NEWER.to_owned()),
    ])
    .unwrap();
    let updated = run(&binary, &url, &["update"]);
    assert_eq!(text(updated.stderr), "");
    assert_eq!(
        text(updated.stdout),
        format!(
            "updated mergelint {} to 9.9.9 at {}\nthe skill for agents changes with it: `mergelint skill` prints the one for 9.9.9\n",
            env!("CARGO_PKG_VERSION"),
            fs::canonicalize(&binary).unwrap().display()
        )
    );
    let heard = heard.join().unwrap();
    assert!(
        heard[0]
            .head
            .starts_with("get /repos/acme/mergelint/releases/latest http/1.1\r\n")
    );
    assert!(
        heard[1]
            .head
            .starts_with("get /repos/acme/mergelint/releases/assets/12 http/1.1\r\n")
    );
    assert!(
        heard[2]
            .head
            .starts_with("get /repos/acme/mergelint/releases/assets/11 http/1.1\r\n")
    );
    assert!(
        heard[2]
            .head
            .contains("accept: application/octet-stream\r\n")
    );
    let now = Command::new(&binary).arg("--version").output().unwrap();
    assert_eq!(text(now.stdout), "mergelint 9.9.9\n");
    let leftovers: Vec<_> = fs::read_dir(binary.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(leftovers, ["mergelint"]);
}

#[test]
fn update_leaves_the_binary_alone_when_it_is_the_newest_when_only_asked_or_when_the_checksum_differs()
 {
    let binary = installed("update-leaves");
    let original = fs::read(&binary).unwrap();
    let (url, _) = http(vec![(
        "200 OK",
        release(&format!("v{}", env!("CARGO_PKG_VERSION"))),
    )])
    .unwrap();
    assert_eq!(
        text(run(&binary, &url, &["update"]).stdout),
        format!(
            "mergelint {} is the newest release\n",
            env!("CARGO_PKG_VERSION")
        )
    );
    let sums = format!("{}  mergelint-{}\n", sum(NEWER), target());
    let (url, heard) = http(vec![
        ("200 OK", release("v9.9.9")),
        ("200 OK", sums.clone()),
    ])
    .unwrap();
    assert_eq!(
        text(run(&binary, &url, &["update", "--check"]).stdout),
        format!(
            "mergelint 9.9.9 is out, and this is {}; `mergelint update` installs it\n",
            env!("CARGO_PKG_VERSION")
        )
    );
    assert_eq!(heard.join().unwrap().len(), 2);
    let tampered = format!("{}  mergelint-{}\n", sum("something else"), target());
    let (url, _) = http(vec![
        ("200 OK", release("v9.9.9")),
        ("200 OK", tampered),
        ("200 OK", NEWER.to_owned()),
    ])
    .unwrap();
    let refused = run(&binary, &url, &["update"]);
    assert_eq!(refused.status.code(), Some(3));
    let said = text(refused.stderr);
    assert!(
        said.contains(&format!(
            "not {} as the release says; nothing was installed",
            sum("something else")
        )),
        "{said}"
    );
    let (url, _) = http(vec![(
        "200 OK",
        "{\"tag_name\":\"v9.9.9\",\"assets\":[]}".to_owned(),
    )])
    .unwrap();
    let unbuilt = run(&binary, &url, &["update"]);
    assert_eq!(
        text(unbuilt.stderr),
        format!(
            "mergelint: the release of 9.9.9 has no mergelint-{}, so there is nothing built for this machine\n",
            target()
        )
    );
    assert_eq!(fs::read(&binary).unwrap(), original);
}

#[test]
fn update_reaches_the_release_through_the_github_cli_and_refuses_a_download_that_is_another_version()
 {
    let binary = installed("update-through-gh");
    let root = binary.parent().unwrap().to_path_buf();
    github_cli(&root.join("tools"), &root).unwrap();
    let older = "#!/bin/sh\necho 'mergelint 1.2.3'\n";
    fs::write(root.join("release.json"), release("v9.9.9")).unwrap();
    fs::write(
        root.join("asset-12"),
        format!("{}  mergelint-{}\n", sum(older), target()),
    )
    .unwrap();
    fs::write(root.join("asset-11"), older).unwrap();
    let original = fs::read(&binary).unwrap();
    let unseen = "{\"message\":\"Not Found\"}".to_owned();
    let (url, heard) = http(vec![
        ("404 Not Found", unseen.clone()),
        ("404 Not Found", unseen),
    ])
    .unwrap();
    let through_gh = |arguments: &[&str]| {
        Command::new(&binary)
            .args(arguments)
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", root.join("tools").display()),
            )
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .env("GITHUB_API_URL", &url)
            .env("MERGELINT_RELEASES", "acme/mergelint")
            .output()
            .unwrap()
    };
    let refused = through_gh(&["update"]);
    assert_eq!(refused.status.code(), Some(3));
    assert_eq!(
        text(refused.stderr),
        "mergelint: without a token: GitHub did not accept the request: Not Found (HTTP 404); so does a private repository this request may not see; through the GitHub CLI: the download is not mergelint 9.9.9, it says \"mergelint 1.2.3\"; nothing was installed\n"
    );
    assert_eq!(fs::read(&binary).unwrap(), original);
    let asked = fs::read_to_string(root.join("asked")).unwrap();
    assert!(
        asked.contains("api\n--header\nAccept: application/octet-stream\nrepos/acme/mergelint/releases/assets/11\n"),
        "{asked}"
    );
    fs::write(root.join("asset-11"), NEWER).unwrap();
    fs::write(
        root.join("asset-12"),
        format!("{}  mergelint-{}\n", sum(NEWER), target()),
    )
    .unwrap();
    let updated = through_gh(&["update"]);
    assert_eq!(text(updated.stderr), "");
    let heard = heard.join().unwrap();
    assert_eq!(heard.len(), 2);
    assert!(heard.iter().all(|request| {
        request
            .head
            .starts_with("get /repos/acme/mergelint/releases/latest http/1.1\r\n")
            && !request.head.contains("authorization:")
    }));
    let now = Command::new(&binary).arg("--version").output().unwrap();
    assert_eq!(text(now.stdout), "mergelint 9.9.9\n");
    let leftovers = fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".mergelint-")
        })
        .count();
    assert_eq!(leftovers, 0);
}

#[test]
fn update_reads_a_public_release_without_a_token_or_the_github_cli() {
    let binary = installed("update-anonymous");
    let sums = format!("{}  mergelint-{}\n", sum(NEWER), target());
    let (url, heard) = http(vec![
        ("200 OK", release("v9.9.9")),
        ("200 OK", sums),
        ("200 OK", NEWER.to_owned()),
    ])
    .unwrap();
    let updated = Command::new(&binary)
        .arg("update")
        .env("PATH", "/usr/bin:/bin")
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env("GITHUB_API_URL", &url)
        .env("MERGELINT_RELEASES", "acme/mergelint")
        .output()
        .unwrap();
    assert_eq!(text(updated.stderr), "");
    assert!(text(updated.stdout).starts_with("updated mergelint "));
    let heard = heard.join().unwrap();
    assert_eq!(heard.len(), 3);
    assert!(
        heard
            .iter()
            .all(|request| !request.head.contains("authorization:"))
    );
    let now = Command::new(&binary).arg("--version").output().unwrap();
    assert_eq!(text(now.stdout), "mergelint 9.9.9\n");
}

#[test]
fn update_says_why_it_could_not_read_without_a_token_when_there_is_no_github_cli() {
    let binary = installed("update-anonymous-refused");
    let nothing = binary.parent().unwrap().join("tools");
    fs::create_dir_all(&nothing).unwrap();
    let (url, heard) = http(vec![(
        "404 Not Found",
        "{\"message\":\"Not Found\"}".to_owned(),
    )])
    .unwrap();
    let original = fs::read(&binary).unwrap();
    let refused = Command::new(&binary)
        .arg("update")
        .env("PATH", &nothing)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env("GITHUB_API_URL", &url)
        .env("MERGELINT_RELEASES", "acme/mergelint")
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(3));
    assert_eq!(
        text(refused.stderr),
        "mergelint: GitHub did not accept the request: Not Found (HTTP 404); so does a private repository this request may not see\n"
    );
    assert_eq!(heard.join().unwrap().len(), 1);
    assert_eq!(fs::read(&binary).unwrap(), original);
}
