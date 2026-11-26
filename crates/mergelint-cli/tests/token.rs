use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

#[test]
fn with_a_token_a_pull_request_is_judged_without_the_github_cli() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("token");
    let empty = folder.join("no-tools");
    fs::create_dir_all(&empty).unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n",
    )
    .unwrap();
    let head = "b".repeat(40);
    let reply = format!(
        "{{\"data\":{{\"repository\":{{\"pullRequest\":{{\"number\":7,\"headRefOid\":\"{head}\",\"title\":\"t\",\"body\":\"b\",\"changedFiles\":0,\"author\":{{\"login\":\"octo\",\"__typename\":\"User\"}},\"comments\":{{\"nodes\":[{{\"author\":{{\"login\":\"octo\"}},\"authorAssociation\":\"OWNER\",\"body\":\"mergelint-checks sha={head} result=pass\"}},{{\"author\":{{\"login\":\"hubot\"}},\"authorAssociation\":\"MEMBER\",\"body\":\"mergelint-verdict sha={head} verdict=PASS\"}}],\"pageInfo\":{{\"hasNextPage\":false,\"endCursor\":null}}}},\"files\":{{\"nodes\":[],\"pageInfo\":{{\"hasNextPage\":false,\"endCursor\":null}}}},\"commits\":{{\"nodes\":[]}}}}}}}}}}"
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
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
    let output = Command::new(env!("CARGO_BIN_EXE_mergelint"))
        .args(["can-merge", "7"])
        .current_dir(&folder)
        .env("PATH", &empty)
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_GRAPHQL_URL")
        .env("GITHUB_TOKEN", "secret-token")
        .env("GITHUB_API_URL", &url)
        .env("GITHUB_REPOSITORY", "acme/widgets")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "can merge\n");
    assert_eq!(output.status.code(), Some(0));
    let (head, sent) = heard.join().unwrap();
    assert!(head.contains("authorization: bearer secret-token\r\n"));
    assert!(
        sent.contains("\"acme\"") && sent.contains("\"widgets\""),
        "{sent}"
    );
}
