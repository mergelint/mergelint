use mergelint_adapter_github::{Endpoints, Github, repository_of};
use mergelint_fakes::github::{
    Commit, Pull, branch, check_run, comment, commit_files, listed, no_commit,
};
use mergelint_fakes::{Heard, http};
use mergelint_model::{Actor, Outcome, RecordKind, Verdict};
use mergelint_ports::{ChangeSource, MergedSource, RecordWriter};
use serde_json::{Value, json};

fn head() -> String {
    "b".repeat(40)
}

fn api(url: &str) -> Github {
    Github::with_token(
        Endpoints::from(Some(url), None),
        "secret-token",
        Some("acme/widgets"),
        "mergelint",
        &["our-bot".to_owned()],
    )
    .unwrap()
}

fn sent(heard: &Heard) -> Value {
    serde_json::from_str(&heard.body).unwrap()
}

fn verdict(word: &str) -> String {
    format!("mergelint-verdict sha={} verdict={word}", head())
}

fn checks() -> String {
    format!("mergelint-checks sha={} result=pass", head())
}

#[test]
fn a_pull_request_is_read_with_one_query_and_the_token() {
    let mut pull = Pull::at(&head());
    pull.comments = vec![
        comment("hubot", "MEMBER", &verdict("PASS"), "10"),
        comment("passerby", "NONE", &verdict("PASS"), "11"),
    ];
    pull.files = vec!["src/list.rs".to_owned()];
    pull.checks = vec![
        check_run("build", "COMPLETED", "SUCCESS"),
        json!({ "__typename": "StatusContext", "context": "license", "state": "PENDING" }),
    ];
    let (url, heard) = http(vec![("200 OK", pull.reply())]).unwrap();
    let change = api(&url).change("7").unwrap();
    assert_eq!(change.head.as_str(), head());
    assert_eq!(change.author, Actor::Person("octo".to_owned()));
    assert_eq!(change.title, "fix(list): stop the flicker");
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
    let asked = sent(&heard[0]);
    assert_eq!(
        asked["variables"],
        json!({ "owner": "acme", "name": "widgets", "number": 7, "comments": null, "files": null })
    );
    assert!(
        asked["query"]
            .as_str()
            .unwrap()
            .contains("pullRequest(number: $number)")
    );
}

#[test]
fn comments_beyond_the_first_hundred_are_fetched_and_none_is_read_twice() {
    let mut first = Pull::at(&head());
    first.comments = vec![comment("octo", "OWNER", "Ready.", "01")];
    first.more_comments = Some("c1".to_owned());
    first.files = vec!["src/list.rs".to_owned()];
    let mut rest = Pull::at(&head());
    rest.comments = vec![comment("hubot", "MEMBER", &verdict("PASS"), "02")];
    rest.changed_files = Some(1);
    let (url, heard) = http(vec![("200 OK", first.reply()), ("200 OK", rest.reply())]).unwrap();
    let change = api(&url).change("#7").unwrap();
    assert_eq!(change.records.len(), 1);
    assert_eq!(change.paths, ["src/list.rs"]);
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[1])["variables"]["comments"], "c1");
    assert_eq!(sent(&heard[1])["variables"]["files"], "f1");
}

#[test]
fn records_on_the_head_commit_count_with_those_on_the_pull_request_in_the_order_written() {
    let mut pull = Pull::at(&head());
    pull.commit_comments = vec![
        comment("octo", "OWNER", &checks(), "05"),
        comment("hubot", "MEMBER", &verdict("FAIL"), "20"),
    ];
    pull.comments = vec![comment("hubot", "MEMBER", &verdict("PASS"), "10")];
    let (url, heard) = http(vec![("200 OK", pull.reply())]).unwrap();
    let change = api(&url).change("7").unwrap();
    let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
    assert_eq!(
        kinds,
        [
            &RecordKind::Checks { passed: true },
            &RecordKind::Verdict(Verdict::Pass),
            &RecordKind::Verdict(Verdict::Fail)
        ]
    );
    heard.join().unwrap();
}

#[test]
fn a_branch_is_looked_up_and_a_link_names_its_own_repository() {
    let (url, heard) = http(vec![
        ("200 OK", branch(Some(7))),
        ("200 OK", Pull::at(&head()).reply()),
        ("200 OK", Pull::at(&head()).reply()),
    ])
    .unwrap();
    let api = api(&url);
    api.change("fix/flicker").unwrap();
    api.change("https://github.com/other/place/pull/9").unwrap();
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[0])["variables"]["branch"], "fix/flicker");
    assert_eq!(sent(&heard[1])["variables"]["number"], 7);
    assert_eq!(
        sent(&heard[2])["variables"],
        json!({ "owner": "other", "name": "place", "number": 9, "comments": null, "files": null })
    );
}

#[test]
fn a_reference_that_names_nothing_is_an_error_that_says_what_it_could_have_been() {
    let missing = json!({ "data": { "repository": { "pullRequest": null } } }).to_string();
    let (url, heard) = http(vec![("200 OK", branch(None)), ("200 OK", missing)]).unwrap();
    let api = api(&url);
    assert_eq!(
        api.change("fix/flicker").unwrap_err().0,
        "fix/flicker is not a pull request number, a full commit hash or a URL, and no open pull request in acme/widgets has it as its branch"
    );
    assert_eq!(
        api.change("8").unwrap_err().0,
        "there is no pull request 8 in acme/widgets"
    );
    heard.join().unwrap();
}

#[test]
fn a_commit_without_a_pull_request_is_read_from_its_message_files_and_comments() {
    let mut commit = Commit::at(&head());
    commit.comments = vec![
        comment("octo", "OWNER", &checks(), "05"),
        comment("passerby", "NONE", &verdict("PASS"), "06"),
    ];
    commit.checks = vec![check_run("build", "COMPLETED", "FAILURE")];
    commit.changed_files = Some(2);
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", commit_files(&["src/list.rs", "db/001.sql"])),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(change.head.as_str(), head());
    assert_eq!(change.author, Actor::Person("octo".to_owned()));
    assert_eq!(change.title, "fix: stop the flicker");
    assert_eq!(change.body, "One render instead of two.");
    assert_eq!(change.paths, ["src/list.rs", "db/001.sql"]);
    assert_eq!(change.records.len(), 1);
    assert_eq!(change.records[0].kind, RecordKind::Checks { passed: true });
    assert_eq!(change.rejected.len(), 1);
    assert_eq!(change.ci[0].outcome, Outcome::Failed);
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[0])["variables"],
        json!({ "owner": "acme", "name": "widgets", "sha": head() })
    );
    assert!(heard[1].head.starts_with(&format!(
        "get /repos/acme/widgets/commits/{}?per_page=100&page=1 http/1.1\r\n",
        head()
    )));
}

#[test]
fn a_commit_that_is_the_head_of_a_pull_request_is_read_as_that_pull_request() {
    let mut commit = Commit::at(&head());
    commit.pulls = vec![(4, "a".repeat(40)), (7, head())];
    let mut pull = Pull::at(&head());
    pull.title = "the pull request's title".to_owned();
    let (url, heard) = http(vec![("200 OK", commit.reply()), ("200 OK", pull.reply())]).unwrap();
    let link = format!("https://github.com/acme/widgets/commit/{}", head());
    let change = api(&url).change(&link).unwrap();
    assert_eq!(change.title, "the pull request's title");
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[1])["variables"]["number"], 7);
}

#[test]
fn a_commit_that_was_not_pushed_is_an_error_that_says_to_push_it() {
    let (url, heard) = http(vec![("200 OK", no_commit())]).unwrap();
    assert_eq!(
        api(&url).change(&head()).unwrap_err().0,
        format!(
            "there is no commit {} in acme/widgets; push it first",
            head()
        )
    );
    heard.join().unwrap();
}

#[test]
fn a_commit_whose_files_are_only_partly_listed_and_an_author_without_an_account() {
    let mut commit = Commit::at(&head());
    commit.login = None;
    commit.changed_files = Some(1);
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", commit_files(&["src/list.rs"])),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(change.author, Actor::Person("Octo Cat".to_owned()));
    heard.join().unwrap();
    let mut large = Commit::at(&head());
    large.changed_files = Some(900);
    let (url, heard) = http(vec![
        ("200 OK", large.reply()),
        ("200 OK", commit_files(&["src/list.rs"])),
    ])
    .unwrap();
    let error = api(&url).change(&head()).unwrap_err().0;
    assert!(
        error.contains("changes 900 files and GitHub listed 1"),
        "{error}"
    );
    heard.join().unwrap();
}

#[test]
fn a_record_goes_to_the_pull_request_or_to_the_commit_it_was_asked_for() {
    let (url, heard) = http(vec![
        ("201 Created", json!({ "id": 1 }).to_string()),
        ("201 Created", json!({ "id": 2 }).to_string()),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.write("7", "on the pull request").unwrap().as_deref(),
        Some("1")
    );
    api.write(&head(), "on the commit").unwrap();
    let heard = heard.join().unwrap();
    assert!(
        heard[0]
            .head
            .starts_with("post /repos/acme/widgets/issues/7/comments http/1.1\r\n")
    );
    assert_eq!(sent(&heard[0]), json!({ "body": "on the pull request" }));
    assert!(heard[1].head.starts_with(&format!(
        "post /repos/acme/widgets/commits/{}/comments http/1.1\r\n",
        head()
    )));
    assert_eq!(sent(&heard[1]), json!({ "body": "on the commit" }));
}

#[test]
fn merged_pull_requests_come_in_one_listing_and_a_long_one_is_read_whole_on_its_own() {
    let mut short = Pull::at(&head());
    short.number = 12;
    short.comments = vec![comment("hubot", "MEMBER", &verdict("PASS"), "10")];
    let mut long = Pull::at(&head());
    long.number = 11;
    long.comments = vec![comment("octo", "OWNER", "Ready.", "01")];
    long.more_comments = Some("c1".to_owned());
    let mut whole = Pull::at(&head());
    whole.number = 11;
    whole.comments = vec![comment("hubot", "MEMBER", &verdict("PASS"), "02")];
    let (url, heard) = http(vec![
        (
            "200 OK",
            listed(vec![short.node(), long.node()], Some("p1")),
        ),
        ("200 OK", whole.reply()),
    ])
    .unwrap();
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
    assert_eq!(sent(&heard[0])["variables"]["limit"], 2);
    assert!(
        sent(&heard[0])["query"]
            .as_str()
            .unwrap()
            .contains("states: [MERGED]")
    );
    assert_eq!(sent(&heard[1])["variables"]["number"], 11);
}

#[test]
fn what_github_refuses_is_an_error_that_says_so() {
    let refused = json!({ "errors": [{ "message": "Could not resolve to a Repository" }] });
    let (url, heard) = http(vec![
        ("200 OK", refused.to_string()),
        (
            "401 Unauthorized",
            json!({ "message": "Bad credentials" }).to_string(),
        ),
    ])
    .unwrap();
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
    let mut crowded = Pull::at(&head()).node();
    crowded["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["pageInfo"]["hasNextPage"] =
        json!(true);
    let reply = json!({ "data": { "repository": { "pullRequest": crowded } } }).to_string();
    let (url, heard) = http(vec![("200 OK", reply)]).unwrap();
    assert_eq!(
        api(&url).change("7").unwrap_err().0,
        "the head has more than 100 CI checks; it cannot be judged from part of them"
    );
    heard.join().unwrap();
}

#[test]
fn without_a_repository_a_number_cannot_be_placed_and_a_link_still_can() {
    let (url, heard) = http(vec![("200 OK", Pull::at(&head()).reply())]).unwrap();
    let nowhere = Github::with_token(
        Endpoints::from(Some(&url), None),
        "secret-token",
        None,
        "mergelint",
        &[],
    )
    .unwrap();
    assert!(
        nowhere
            .change("7")
            .unwrap_err()
            .0
            .starts_with("mergelint cannot tell which repository this is")
    );
    nowhere
        .change("https://github.com/other/place/pull/9")
        .unwrap();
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
    assert!(Github::with_token(given, "t", Some("not-a-repository"), "mergelint", &[]).is_err());
}

#[test]
fn a_written_comment_is_amended_where_it_was_written() {
    let (url, heard) = http(vec![
        ("200 OK", json!({ "id": 41 }).to_string()),
        ("200 OK", json!({ "id": 42 }).to_string()),
    ])
    .unwrap();
    let api = api(&url);
    api.amend("7", "41", "the whole comment again").unwrap();
    api.amend(&head(), "42", "on the commit").unwrap();
    let heard = heard.join().unwrap();
    assert!(
        heard[0]
            .head
            .starts_with("patch /repos/acme/widgets/issues/comments/41 http/1.1\r\n")
    );
    assert_eq!(
        sent(&heard[0]),
        json!({ "body": "the whole comment again" })
    );
    assert!(
        heard[1]
            .head
            .starts_with("patch /repos/acme/widgets/comments/42 http/1.1\r\n")
    );
}

#[test]
fn comments_are_retired_by_marking_them_outdated() {
    let done =
        json!({ "data": { "minimizeComment": { "minimizedComment": { "isMinimized": true } } } });
    let (url, heard) = http(vec![
        ("200 OK", done.to_string()),
        ("200 OK", done.to_string()),
    ])
    .unwrap();
    api(&url)
        .retire(&["comment-05".to_owned(), "comment-10".to_owned()])
        .unwrap();
    let heard = heard.join().unwrap();
    assert_eq!(heard.len(), 2);
    assert_eq!(sent(&heard[0])["variables"], json!({ "id": "comment-05" }));
    assert!(
        sent(&heard[0])["query"]
            .as_str()
            .unwrap()
            .contains("classifier: OUTDATED")
    );
}

#[test]
fn a_comment_already_folded_or_not_ours_to_fold_is_not_offered_for_retiring() {
    let mut folded = comment("hubot", "MEMBER", &verdict("PASS"), "10");
    folded["isMinimized"] = json!(true);
    let mut locked = comment("hubot", "MEMBER", &verdict("FAIL"), "11");
    locked["viewerCanMinimize"] = json!(false);
    let mut pull = Pull::at(&head());
    pull.comments = vec![folded, locked, comment("hubot", "MEMBER", &checks(), "12")];
    let (url, heard) = http(vec![("200 OK", pull.reply())]).unwrap();
    let change = api(&url).change("7").unwrap();
    let sources: Vec<Option<&str>> = change
        .records
        .iter()
        .map(|record| record.comment.as_deref())
        .collect();
    assert_eq!(sources, [None, None, Some("comment-12")]);
    heard.join().unwrap();
}
