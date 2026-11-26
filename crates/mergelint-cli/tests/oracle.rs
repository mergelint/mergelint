#![cfg(unix)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::thread::{self, JoinHandle};

const RULE: &str = "[rule.\"team/says-why\"]\nsummary = \"The description says why.\"\nask = \"Does this say why the change is needed?\"\notherwise = \"the description does not say why\"\n";

fn jev(probability: &str) -> (String, JoinHandle<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/systemone", listener.local_addr().unwrap());
    let reply =
        format!("{{\"answers\":{{\"answer\":{{\"type\":\"noul\",\"noul\":{probability}}}}}}}");
    let heard = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut head = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            let line = line.to_ascii_lowercase();
            if let Some(value) = line.strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            head.push_str(&line);
        }
        let mut sent = vec![0; length];
        reader.read_exact(&mut sent).unwrap();
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        );
        stream.write_all(answer.as_bytes()).unwrap();
        (head, String::from_utf8(sent).unwrap())
    });
    (url, heard)
}

fn judged(name: &str, config: &str, key: Option<&str>) -> Output {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let tools = folder.join("tools");
    fs::create_dir_all(&tools).unwrap();
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    let pull = format!(
        "{{\"headRefOid\":\"{}\",\"author\":{{\"login\":\"octo\",\"is_bot\":false}},\"title\":\"fix: stop the flicker\",\"body\":\"One render instead of two.\",\"comments\":[],\"files\":[],\"changedFiles\":0,\"statusCheckRollup\":[]}}",
        "b".repeat(40)
    );
    fs::write(folder.join("pull.json"), pull).unwrap();
    let program = tools.join("gh");
    let script = format!(
        "#!/bin/sh\n/bin/cat '{}'\n",
        folder.join("pull.json").display()
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_mergelint"));
    command
        .args(["can-merge", "7"])
        .current_dir(&folder)
        .env("PATH", &tools)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env_remove("TYPESAFE_API_KEY");
    if let Some(key) = key {
        command.env("TYPESAFE_API_KEY", key);
    }
    command.output().unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn with_a_key_the_oracle_is_asked_and_a_likely_no_stops_the_merge() {
    let (url, heard) = jev("0.03");
    let config =
        format!("{RULE}\n[oracle]\nuse = \"jev\"\nmodel = \"jev-test\"\nurl = \"{url}\"\n");
    let output = judged("oracle-no", &config, Some("secret-key"));
    assert_eq!(
        text(output.stdout),
        "error  team/says-why  the description does not say why\ncannot merge\n"
    );
    assert_eq!(output.status.code(), Some(1));
    let (head, sent) = heard.join().unwrap();
    assert!(head.contains("authorization: bearer secret-key\r\n"));
    assert!(sent.contains("jev-test"), "{sent}");
    assert!(
        sent.contains("Does this say why the change is needed?"),
        "{sent}"
    );
    assert!(
        sent.contains("fix: stop the flicker\\n\\nOne render instead of two."),
        "{sent}"
    );
}

#[test]
fn with_a_key_a_likely_yes_finds_nothing() {
    let (url, heard) = jev("0.97");
    let config = format!("{RULE}\n[oracle]\nuse = \"jev\"\nurl = \"{url}\"\n");
    let output = judged("oracle-yes", &config, Some("secret-key"));
    assert_eq!(text(output.stdout), "can merge\n");
    let (_, sent) = heard.join().unwrap();
    assert!(sent.contains("jev-latest"), "{sent}");
}

#[test]
fn without_a_key_the_question_is_not_judged_and_everything_else_is() {
    let config = format!("{RULE}\n[oracle]\nuse = \"jev\"\nurl = \"http://127.0.0.1:9/unused\"\n");
    let output = judged("oracle-no-key", &config, None);
    assert_eq!(
        text(output.stdout),
        "warn   team/says-why  not judged: no oracle answered \"Does this say why the change is needed?\"\ncan merge\n"
    );
    assert_eq!(
        text(output.stderr),
        "mergelint: [oracle] is set and TYPESAFE_API_KEY is not, so rules that ask a question are not judged\n"
    );
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn an_oracle_that_cannot_be_reached_warns_with_the_reason_and_does_not_stop_the_merge() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/systemone", listener.local_addr().unwrap());
    drop(listener);
    let config = format!("{RULE}\n[oracle]\nuse = \"jev\"\nurl = \"{url}\"\n");
    let output = judged("oracle-down", &config, Some("secret-key"));
    let shown = text(output.stdout);
    assert!(
        shown.starts_with("warn   team/says-why  not judged: Jev did not answer"),
        "{shown}"
    );
    assert!(shown.ends_with("\ncan merge\n"), "{shown}");
    assert!(!shown.contains("secret-key"));
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn an_oracle_this_build_does_not_have_is_an_error() {
    let config = format!("{RULE}\n[oracle]\nuse = \"crystal-ball\"\n");
    let output = judged("oracle-unknown", &config, Some("secret-key"));
    assert_eq!(
        text(output.stderr),
        "mergelint: mergelint.toml: [oracle] uses crystal-ball, and the only oracle in this build is jev\n"
    );
    assert_eq!(output.status.code(), Some(3));
}
