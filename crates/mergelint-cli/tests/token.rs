use mergelint_fakes::github::{Pull, comment};
use mergelint_fakes::http;
use std::fs;
use std::process::Command;

#[test]
fn with_a_token_a_pull_request_is_judged_without_the_github_cli() {
    let folder = mergelint_fakes::fresh_folder(env!("CARGO_TARGET_TMPDIR"), "token").unwrap();
    let empty = folder.join("no-tools");
    fs::create_dir_all(&empty).unwrap();
    fs::write(
        folder.join("mergelint.toml"),
        "extends = [\"mergelint/recommended\"]\n",
    )
    .unwrap();
    let head = "b".repeat(40);
    let mut pull = Pull::at(&head);
    pull.comments = vec![
        comment(
            "octo",
            "OWNER",
            &format!("mergelint-checks sha={head} result=pass"),
            "05",
        ),
        comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-verdict sha={head} verdict=PASS"),
            "10",
        ),
    ];
    let no_rules = "{\"data\":{\"repository\":{\"object\":null}}}".to_owned();
    let (url, heard) = http(vec![("200 OK", no_rules), ("200 OK", pull.reply())]).unwrap();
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
    let heard = heard.join().unwrap();
    assert!(
        heard[0]
            .head
            .contains("authorization: bearer secret-token\r\n")
    );
    assert!(
        heard[0].body.contains("\"acme\"") && heard[0].body.contains("\"widgets\""),
        "{}",
        heard[0].body
    );
}
