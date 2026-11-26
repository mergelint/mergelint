use mergelint_adapter_github::{Endpoints, GithubApi, repository_of};
use mergelint_model::{Actor, Outcome, RecordKind, Verdict};
use mergelint_ports::{ChangeSource, MergedSource, RecordWriter};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

struct Heard {
    head: String,
    body: Value,
}

fn stand_in(replies: Vec<(&'static str, Value)>) -> (String, JoinHandle<Vec<Heard>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let heard = thread::spawn(move || {
        let mut heard = Vec::new();
        for (status, reply) in replies {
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
            let reply = reply.to_string();
            let answer = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            stream.write_all(answer.as_bytes()).unwrap();
            heard.push(Heard {
                head,
                body: serde_json::from_slice(&sent).unwrap(),
            });
        }
        heard
    });
    (url, heard)
}

fn api(url: &str) -> GithubApi {
    GithubApi::new(
        Endpoints::from(Some(url), None),
        "secret-token",
        "acme/widgets",
        "mergelint",
        &["our-bot".to_owned()],
    )
    .unwrap()
}

fn comment(login: &str, association: &str, body: &str) -> Value {
    json!({ "author": { "login": login }, "authorAssociation": association, "body": body })
}

fn node(number: u64, comments: Value, next_comments: Option<&str>) -> Value {
    json!({
        "number": number,
        "headRefOid": "b".repeat(40),
        "title": "fix(list): stop the flicker",
        "body": "## Why\nIt flickered.\n",
        "changedFiles": 1,
        "author": { "login": "octo", "__typename": "User" },
        "comments": {
            "nodes": comments,
            "pageInfo": { "hasNextPage": next_comments.is_some(), "endCursor": next_comments }
        },
        "files": {
            "nodes": [{ "path": "src/list.rs" }],
            "pageInfo": { "hasNextPage": false, "endCursor": "f1" }
        },
        "commits": { "nodes": [{ "commit": { "statusCheckRollup": { "contexts": {
            "nodes": [
                { "__typename": "CheckRun", "name": "build", "status": "COMPLETED", "conclusion": "SUCCESS" },
                { "__typename": "StatusContext", "context": "license", "state": "PENDING" }
            ],
            "pageInfo": { "hasNextPage": false }
        } } } }] }
    })
}

fn one(node: Value) -> Value {
    json!({ "data": { "repository": { "pullRequest": node } } })
}

fn pass() -> String {
    format!("mergelint-verdict sha={} verdict=PASS", "b".repeat(40))
}

#[test]
fn a_pull_request_is_read_with_one_query_and_the_token() {
    let comments = json!([
        comment("hubot", "MEMBER", &pass()),
        comment("passerby", "NONE", &pass())
    ]);
    let (url, heard) = stand_in(vec![("200 OK", one(node(7, comments, None)))]);
    let change = api(&url).change("7").unwrap();
    assert_eq!(change.head.as_str(), "b".repeat(40));
    assert_eq!(change.author, Actor::Person("octo".to_owned()));
    assert_eq!(change.paths, ["src/list.rs"]);
    assert_eq!(change.records.len(), 1);
    assert_eq!(change.records[0].kind, RecordKind::Verdict(Verdict::Pass));
    assert_eq!(change.rejected.len(), 1);
    let outcomes: Vec<Outcome> = change.ci.iter().map(|check| check.outcome).collect();
    assert_eq!(outcomes, [Outcome::Passed, Outcome::Pending]);
    let heard = heard.join().unwrap();
    assert!(heard[0].head.starts_with("post /graphql http/1.1\r\n"));
    assert!(
        heard[0]
            .head
            .contains("authorization: bearer secret-token\r\n")
    );
    assert!(heard[0].head.contains("user-agent: mergelint\r\n"));
    assert_eq!(
        heard[0].body["variables"],
        json!({ "owner": "acme", "name": "widgets", "number": 7, "comments": null, "files": null })
    );
    assert!(
        heard[0].body["query"]
            .as_str()
            .unwrap()
            .contains("pullRequest(number: $number)")
    );
}

#[test]
fn comments_beyond_the_first_hundred_are_fetched_and_none_is_read_twice() {
    let first = json!([comment("octo", "OWNER", "Ready.")]);
    let mut rest = node(7, json!([comment("hubot", "MEMBER", &pass())]), None);
    rest["files"]["nodes"] = json!([]);
    let (url, heard) = stand_in(vec![
        ("200 OK", one(node(7, first, Some("c1")))),
        ("200 OK", one(rest)),
    ]);
    let change = api(&url).change("#7").unwrap();
    assert_eq!(change.records.len(), 1);
    assert_eq!(change.paths, ["src/list.rs"]);
    let heard = heard.join().unwrap();
    assert_eq!(heard[1].body["variables"]["comments"], "c1");
    assert_eq!(heard[1].body["variables"]["files"], "f1");
}

#[test]
fn a_branch_is_looked_up_and_a_link_names_its_own_repository() {
    let found =
        json!({ "data": { "repository": { "pullRequests": { "nodes": [{ "number": 7 }] } } } });
    let (url, heard) = stand_in(vec![
        ("200 OK", found),
        ("200 OK", one(node(7, json!([]), None))),
        ("200 OK", one(node(9, json!([]), None))),
    ]);
    let api = api(&url);
    api.change("fix/flicker").unwrap();
    api.change("https://github.com/other/place/pull/9").unwrap();
    let heard = heard.join().unwrap();
    assert_eq!(heard[0].body["variables"]["branch"], "fix/flicker");
    assert_eq!(heard[1].body["variables"]["number"], 7);
    assert_eq!(
        heard[2].body["variables"],
        json!({ "owner": "other", "name": "place", "number": 9, "comments": null, "files": null })
    );
}

#[test]
fn a_branch_without_an_open_pull_request_and_a_number_without_one_are_errors() {
    let none = json!({ "data": { "repository": { "pullRequests": { "nodes": [] } } } });
    let (url, heard) = stand_in(vec![("200 OK", none), ("200 OK", one(Value::Null))]);
    let api = api(&url);
    assert_eq!(
        api.change("fix/flicker").unwrap_err().0,
        "no open pull request in acme/widgets has the branch fix/flicker as its head"
    );
    assert_eq!(
        api.change("8").unwrap_err().0,
        "there is no pull request 8 in acme/widgets"
    );
    heard.join().unwrap();
}

#[test]
fn merged_pull_requests_come_in_one_listing_and_a_long_one_is_read_whole_on_its_own() {
    let listed = json!({ "data": { "repository": { "pullRequests": {
        "nodes": [
            node(12, json!([comment("hubot", "MEMBER", &pass())]), None),
            node(11, json!([comment("octo", "OWNER", "Ready.")]), Some("c1"))
        ],
        "pageInfo": { "hasNextPage": true, "endCursor": "p1" }
    } } } });
    let whole = one(node(11, json!([comment("hubot", "MEMBER", &pass())]), None));
    let (url, heard) = stand_in(vec![("200 OK", listed), ("200 OK", whole)]);
    let merged = api(&url).merged(2).unwrap();
    let read: Vec<(&str, usize)> = merged
        .iter()
        .map(|one| {
            (
                one.reference.as_str(),
                one.change.as_ref().unwrap().records.len(),
            )
        })
        .collect();
    assert_eq!(read, [("#12", 1), ("#11", 1)]);
    assert_eq!(merged[0].title, "fix(list): stop the flicker");
    let heard = heard.join().unwrap();
    assert_eq!(heard[0].body["variables"]["limit"], 2);
    assert!(
        heard[0].body["query"]
            .as_str()
            .unwrap()
            .contains("states: [MERGED]")
    );
    assert_eq!(heard[1].body["variables"]["number"], 11);
}

#[test]
fn a_record_is_posted_as_a_comment_on_the_pull_request() {
    let (url, heard) = stand_in(vec![("201 Created", json!({ "id": 1 }))]);
    api(&url)
        .write("7", "mergelint-checks sha=abc result=pass")
        .unwrap();
    let heard = heard.join().unwrap();
    assert!(
        heard[0]
            .head
            .starts_with("post /repos/acme/widgets/issues/7/comments http/1.1\r\n")
    );
    assert_eq!(
        heard[0].body,
        json!({ "body": "mergelint-checks sha=abc result=pass" })
    );
}

#[test]
fn what_github_refuses_is_an_error_that_says_so() {
    let refused = json!({ "errors": [{ "message": "Could not resolve to a Repository" }] });
    let (url, heard) = stand_in(vec![
        ("200 OK", refused),
        ("401 Unauthorized", json!({ "message": "Bad credentials" })),
    ]);
    let api = api(&url);
    assert_eq!(
        api.change("7").unwrap_err().0,
        "GitHub refused the query: Could not resolve to a Repository"
    );
    let unauthorized = api.change("7").unwrap_err().0;
    assert!(unauthorized.contains("401"), "{unauthorized}");
    assert!(unauthorized.contains("GITHUB_TOKEN"), "{unauthorized}");
    heard.join().unwrap();
}

#[test]
fn a_head_with_more_ci_checks_than_one_page_is_not_judged_from_part_of_them() {
    let mut crowded = node(7, json!([]), None);
    crowded["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["pageInfo"]["hasNextPage"] =
        json!(true);
    let (url, heard) = stand_in(vec![("200 OK", one(crowded))]);
    assert_eq!(
        api(&url).change("7").unwrap_err().0,
        "the head has more than 100 CI checks; it cannot be judged from part of them"
    );
    heard.join().unwrap();
}

#[test]
fn the_token_is_not_in_what_debugging_prints() {
    let shown = format!("{:?}", api("http://127.0.0.1:9"));
    assert!(!shown.contains("secret-token"), "{shown}");
}

#[test]
fn a_remote_names_its_host_and_repository_however_it_is_written() {
    let cases = [
        (
            "https://github.com/acme/widgets.git",
            Some(("github.com", "acme/widgets")),
        ),
        (
            "https://github.com/acme/widgets",
            Some(("github.com", "acme/widgets")),
        ),
        (
            "https://github.com/acme/widgets/",
            Some(("github.com", "acme/widgets")),
        ),
        (
            "git@github.com:acme/widgets.git",
            Some(("github.com", "acme/widgets")),
        ),
        (
            "ssh://git@github.com/acme/widgets",
            Some(("github.com", "acme/widgets")),
        ),
        (
            "ssh://git@git.example.com:2222/acme/widgets.git",
            Some(("git.example.com", "acme/widgets")),
        ),
        (
            "https://token@git.example.com/acme/widgets.git\n",
            Some(("git.example.com", "acme/widgets")),
        ),
        ("https://gitlab.com/group/sub/project.git", None),
        ("/srv/git/widgets.git", None),
        ("", None),
    ];
    for (remote, expected) in cases {
        let expected = expected.map(|(host, repository)| (host.to_owned(), repository.to_owned()));
        assert_eq!(repository_of(remote), expected, "{remote}");
    }
}

#[test]
fn the_endpoints_follow_the_host_the_api_is_on() {
    let public = Endpoints::from(None, None);
    assert_eq!(public.rest, "https://api.github.com");
    assert_eq!(public.graphql, "https://api.github.com/graphql");
    let enterprise = Endpoints::from(Some("https://git.example.com/api/v3/"), None);
    assert_eq!(enterprise.rest, "https://git.example.com/api/v3");
    assert_eq!(enterprise.graphql, "https://git.example.com/api/graphql");
    let given = Endpoints::from(Some("https://a.example"), Some("https://b.example/gql"));
    assert_eq!(given.graphql, "https://b.example/gql");
    assert!(GithubApi::new(given, "t", "not-a-repository", "mergelint", &[]).is_err());
}
