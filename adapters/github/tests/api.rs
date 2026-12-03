use mergelint_adapter_github::{Endpoints, Github, repository_of};
use mergelint_fakes::github::{
    Commit, ONTO, Pull, branch, branches, check_run, comment, commit_files, commit_files_moved,
    compared, compared_moved, compared_through, no_commit, own, pull_files, rest_of_head,
};
use mergelint_fakes::{Heard, http};
use mergelint_model::{Actor, Outcome, RecordKind, Sha, Span, Verdict};
use mergelint_ports::{ChangeSource, Lander, RecordWriter, RulesSource};
use serde_json::{Value, json};

fn head() -> String {
    "b".repeat(40)
}

fn alone_since_its_parent() -> Option<Span> {
    Some(Span {
        base: Sha::parse(&"9".repeat(40)).ok(),
        commits: 1,
    })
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

fn alone() -> String {
    compared(1, &"a".repeat(40), &["src/list.rs"])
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
fn a_page_that_says_more_follows_and_not_where_is_not_asked_for_again() {
    for connection in ["comments", "files"] {
        let mut reply: Value = serde_json::from_str(&Pull::at(&head()).reply()).unwrap();
        reply["data"]["repository"]["pullRequest"][connection]["pageInfo"] =
            json!({ "hasNextPage": true, "endCursor": null });
        let (url, heard) = http(vec![("200 OK", reply.to_string())]).unwrap();
        assert_eq!(
            api(&url).change("7").unwrap_err().0,
            format!(
                "GitHub says there are more {connection} and not where they go on; the change cannot be judged from part of them"
            )
        );
        assert_eq!(heard.join().unwrap().len(), 1);
    }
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
        ("200 OK", branch("fix/flicker", Some(7))),
        ("200 OK", Pull::at(&head()).reply()),
        ("200 OK", Pull::at(&head()).reply()),
    ])
    .unwrap();
    let api = api(&url);
    api.change("fix/flicker").unwrap();
    api.change("https://github.com/other/place/pull/9#issuecomment-7196692348")
        .unwrap();
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[0])["variables"],
        json!({ "owner": "acme", "name": "widgets", "branch": "fix/flicker", "after": null })
    );
    let lookup = sent(&heard[0])["query"].as_str().unwrap().to_owned();
    assert!(!lookup.contains("OPEN"), "{lookup}");
    assert!(lookup.contains("direction: DESC"), "{lookup}");
    assert_eq!(sent(&heard[1])["variables"]["number"], 7);
    assert_eq!(
        sent(&heard[2])["variables"],
        json!({ "owner": "other", "name": "place", "number": 9, "comments": null, "files": null })
    );
}

#[test]
fn a_reference_that_names_nothing_is_an_error_that_says_what_it_could_have_been() {
    let missing = json!({ "data": { "repository": { "pullRequest": null } } }).to_string();
    let (url, heard) = http(vec![
        ("200 OK", branch("fix/flicker", None)),
        ("200 OK", missing),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.change("fix/flicker").unwrap_err().0,
        "fix/flicker is not a pull request number, a full commit hash or a URL, and no pull request in acme/widgets was opened from a branch of that name in the repository itself"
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
        ("200 OK", alone()),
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
    let asked = sent(&heard[0])["query"].as_str().unwrap().to_owned();
    assert!(
        asked.contains("parents(first: 1) { nodes { oid } }"),
        "{asked}"
    );
    assert!(heard[1].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/main...{}?per_page=1&page=1 http/1.1\r\n",
        head()
    )));
    assert_eq!(change.span, alone_since_its_parent());
    assert!(heard[2].head.starts_with(&format!(
        "get /repos/acme/widgets/commits/{}?per_page=100&page=1 http/1.1\r\n",
        head()
    )));
}

#[test]
fn a_commit_that_is_the_head_of_a_pull_request_is_read_as_that_pull_request() {
    let mut commit = Commit::at(&head());
    commit.pulls = vec![
        (
            4,
            "a".repeat(40),
            "acme/widgets".to_owned(),
            "main".to_owned(),
        ),
        (7, head(), "acme/widgets".to_owned(), "main".to_owned()),
    ];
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
        ("200 OK", alone()),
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
        ("200 OK", alone()),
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
fn a_head_with_more_ci_checks_than_one_page_is_read_to_the_end() {
    let mut crowded = Pull::at(&head());
    crowded.checks = vec![check_run("lint", "COMPLETED", "SUCCESS")];
    crowded.more_checks = Some("k1".to_owned());
    let second = [check_run("test", "COMPLETED", "FAILURE")];
    let third = [check_run("build", "COMPLETED", "SUCCESS")];
    let (url, heard) = http(vec![
        ("200 OK", crowded.reply()),
        ("200 OK", rest_of_head(None, Some((&second, Some("k2"))))),
        ("200 OK", rest_of_head(None, Some((&third, None)))),
    ])
    .unwrap();
    let change = api(&url).change("7").unwrap();
    let ci: Vec<(&str, Outcome)> = change
        .ci
        .iter()
        .map(|check| (check.name.as_str(), check.outcome))
        .collect();
    assert_eq!(
        ci,
        [
            ("lint", Outcome::Passed),
            ("test", Outcome::Failed),
            ("build", Outcome::Passed)
        ]
    );
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[1])["variables"],
        json!({
            "owner": "acme",
            "name": "widgets",
            "sha": head(),
            "comments": null,
            "checks": "k1",
            "withComments": false,
            "withChecks": true
        })
    );
    assert_eq!(sent(&heard[2])["variables"]["checks"], "k2");
    let asked = sent(&heard[1])["query"].as_str().unwrap().to_owned();
    for part in [
        "comments(first: 100, after: $comments) @include(if: $withComments)",
        "statusCheckRollup @include(if: $withChecks) { contexts(first: 100, after: $checks)",
        "pageInfo { hasNextPage endCursor }",
    ] {
        assert!(asked.contains(part), "{asked}");
    }
    let first = sent(&heard[0])["query"].as_str().unwrap().to_owned();
    assert_eq!(
        first.matches("pageInfo { hasNextPage endCursor }").count(),
        4,
        "{first}"
    );
}

#[test]
fn records_in_comments_on_the_head_commit_past_the_first_page_still_count() {
    let mut busy = Commit::at(&head());
    busy.comments = vec![comment("octo", "MEMBER", &checks(), "01")];
    busy.more_comments = Some("c1".to_owned());
    let rest = [comment("hubot", "MEMBER", &verdict("PASS"), "02")];
    let (url, heard) = http(vec![
        ("200 OK", busy.reply()),
        ("200 OK", alone()),
        ("200 OK", commit_files(&["src/list.rs"])),
        ("200 OK", rest_of_head(Some((&rest, None)), None)),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
    assert_eq!(
        kinds,
        [
            &RecordKind::Checks { passed: true },
            &RecordKind::Verdict(Verdict::Pass)
        ]
    );
    let heard = heard.join().unwrap();
    let asked = &sent(&heard[3])["variables"];
    assert_eq!(
        (
            &asked["comments"],
            &asked["withComments"],
            &asked["withChecks"]
        ),
        (&json!("c1"), &json!(true), &json!(false))
    );
}

#[test]
fn a_head_whose_rest_cannot_be_read_is_not_judged_from_part_of_it() {
    let mut crowded = Pull::at(&head());
    crowded.more_checks = Some("k1".to_owned());
    let gone = json!({ "data": { "repository": { "object": null } } }).to_string();
    let (url, heard) = http(vec![("200 OK", crowded.reply()), ("200 OK", gone)]).unwrap();
    assert_eq!(
        api(&url).change("7").unwrap_err().0,
        format!(
            "GitHub's answer about the rest of the head {} is not in a shape mergelint knows; it cannot be judged from part of its comments or CI checks",
            head()
        )
    );
    heard.join().unwrap();
    let mut nowhere = Pull::at(&head()).node();
    nowhere["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["pageInfo"] =
        json!({ "hasNextPage": true });
    let reply = json!({ "data": { "repository": { "pullRequest": nowhere } } }).to_string();
    let (url, heard) = http(vec![("200 OK", reply)]).unwrap();
    assert_eq!(
        api(&url).change("7").unwrap_err().0,
        "GitHub says there are more CI checks and not where they go on; the change cannot be judged from part of them"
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

#[test]
fn a_pull_request_in_another_repository_or_from_a_fork_does_not_stand_in_for_the_commit() {
    for (repository, cross) in [("upstream/widgets", false), ("acme/widgets", true)] {
        let mut commit = Commit::at(&head());
        commit.pulls = vec![(14783, head(), repository.to_owned(), "main".to_owned())];
        let mut reply: Value = serde_json::from_str(&commit.reply()).unwrap();
        reply["data"]["repository"]["object"]["associatedPullRequests"]["nodes"][0]["isCrossRepository"] =
            json!(cross);
        let (url, heard) = http(vec![
            ("200 OK", reply.to_string()),
            ("200 OK", alone()),
            ("200 OK", commit_files(&["src/list.rs"])),
        ])
        .unwrap();
        let change = api(&url).change(&head()).unwrap();
        assert_eq!(change.title, "fix: stop the flicker", "{repository}");
        let heard = heard.join().unwrap();
        assert!(
            heard[2]
                .head
                .starts_with("get /repos/acme/widgets/commits/")
        );
    }
}

#[test]
fn forty_zeros_are_a_commit_hash_and_a_short_or_shouted_hash_gets_a_hint() {
    let zeros = "0".repeat(40);
    let (url, heard) = http(vec![
        ("200 OK", no_commit()),
        ("200 OK", branch("73c545e", None)),
        ("200 OK", branch(&"B".repeat(40), None)),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.change(&zeros).unwrap_err().0,
        format!("there is no commit {zeros} in acme/widgets; push it first")
    );
    for hashlike in ["73c545e", &"B".repeat(40)] {
        let error = api.change(hashlike).unwrap_err().0;
        assert!(
            error.ends_with("; a commit is named by its full hash, in lower case"),
            "{error}"
        );
    }
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[0])["variables"]["sha"], zeros);
}

#[test]
fn a_commit_whose_files_github_does_not_list_is_not_taken_to_change_none() {
    let mut commit = Commit::at(&head());
    commit.changed_files = None;
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", alone()),
        ("200 OK", json!({ "sha": head() }).to_string()),
    ])
    .unwrap();
    let unlisted = api(&url).change(&head()).unwrap_err();
    assert_eq!(
        unlisted.0,
        format!(
            "GitHub's list of the files of the commit {} is not in a shape mergelint knows; it cannot be judged from part of its files",
            head()
        )
    );
    assert_eq!(heard.join().unwrap().len(), 3);
}

#[test]
fn a_commit_with_more_files_than_can_be_listed_is_not_judged_from_part_of_them() {
    let names: Vec<String> = (0..100)
        .map(|index| format!("src/file{index}.rs"))
        .collect();
    let page: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut commit = Commit::at(&head());
    commit.changed_files = None;
    let mut replies = vec![("200 OK", commit.reply()), ("200 OK", alone())];
    replies.extend((0..30).map(|_| ("200 OK", commit_files(&page))));
    let (url, heard) = http(replies).unwrap();
    assert_eq!(
        api(&url).change(&head()).unwrap_err().0,
        format!(
            "the commit {} changes more files than GitHub lists; it cannot be judged from part of its files",
            head()
        )
    );
    assert_eq!(heard.join().unwrap().len(), 32);
}

#[test]
fn a_write_github_rejects_is_an_error_and_never_reported_as_written() {
    let rejected = json!({
        "message": "Validation Failed",
        "errors": [{ "resource": "CommitComment", "code": "custom", "field": "body" }]
    });
    let (url, heard) = http(vec![
        ("422 Unprocessable Entity", rejected.to_string()),
        ("422 Unprocessable Entity", rejected.to_string()),
    ])
    .unwrap();
    let api = api(&url);
    let written = api.write("7", "too long").unwrap_err().0;
    assert!(written.contains("422"), "{written}");
    assert!(api.amend("7", "41", "too long").is_err());
    heard.join().unwrap();
}

#[test]
fn a_commit_stands_for_everything_since_the_default_branch() {
    let base = "a".repeat(40);
    let mut commit = Commit::at(&head());
    commit.default_branch = Some("trunk".to_owned());
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        (
            "200 OK",
            compared(
                3,
                &base,
                &["db/migrations/001.sql", "src/list.rs", "docs/a.md"],
            ),
        ),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(
        change.paths,
        ["db/migrations/001.sql", "src/list.rs", "docs/a.md"]
    );
    let span = change.span.unwrap();
    assert_eq!(span.base.unwrap().as_str(), base);
    assert_eq!(span.commits, 3);
    assert_eq!(change.title, "fix: stop the flicker");
    let heard = heard.join().unwrap();
    assert_eq!(heard.len(), 2);
    assert!(heard[1].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/trunk...{}?per_page=1&page=1 http/1.1\r\n",
        head()
    )));
}

#[test]
fn a_pull_request_and_a_commit_say_which_commit_the_branch_they_land_on_is_at() {
    let onto = |change: mergelint_model::Change| change.proposed.onto.map(|onto| onto.to_string());
    let mut gone = Pull::at(&head());
    gone.onto = None;
    let mut detached = Commit::at(&head());
    detached.onto = None;
    let (url, heard) = http(vec![
        ("200 OK", Pull::at(&head()).reply()),
        ("200 OK", gone.reply()),
        ("200 OK", Commit::at(&head()).reply()),
        ("200 OK", compared(3, &"a".repeat(40), &["src/list.rs"])),
        ("200 OK", detached.reply()),
        ("200 OK", compared(3, &"a".repeat(40), &["src/list.rs"])),
    ])
    .unwrap();
    let github = api(&url);
    assert_eq!(onto(github.change("7").unwrap()).as_deref(), Some(ONTO));
    assert_eq!(onto(github.change("7").unwrap()), None);
    assert_eq!(onto(github.change(&head()).unwrap()).as_deref(), Some(ONTO));
    assert_eq!(onto(github.change(&head()).unwrap()), None);
    let heard = heard.join().unwrap();
    assert!(
        sent(&heard[0])["query"]
            .as_str()
            .unwrap()
            .contains("baseRef { target { oid } }")
    );
    assert!(
        sent(&heard[2])["query"]
            .as_str()
            .unwrap()
            .contains("defaultBranchRef { name target { oid } }")
    );
}

fn numbered(index: usize) -> String {
    format!("{index:040x}")
}

#[test]
fn where_verdicts_build_on_earlier_ones_a_commit_brings_the_records_on_the_commits_it_grew_from() {
    let (first, second) = ("c".repeat(40), "d".repeat(40));
    let mut commit = Commit::at(&head());
    commit.comments = vec![comment("octo", "OWNER", &checks(), "30")];
    let mut passed_later = Commit::at(&first);
    passed_later.comments = vec![comment(
        "hubot",
        "MEMBER",
        &format!("mergelint-verdict sha={first} verdict=PASS by=other"),
        "20",
    )];
    let mut failed = Commit::at(&second);
    failed.comments = vec![
        comment(
            "hubot",
            "MEMBER",
            &format!("mergelint-verdict sha={second} verdict=FAIL by=verifier"),
            "10",
        ),
        comment(
            "hubot",
            "MEMBER",
            &format!("{}\n\nAs said at sha={second}.", verdict("PASS")),
            "11",
        ),
        comment("octo", "OWNER", "Thanks.", "12"),
    ];
    let through = compared_through(
        &"a".repeat(40),
        &[&first, &second, &head()],
        &["src/list.rs"],
    );
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", through.clone()),
        ("200 OK", own(&[&passed_later, &failed])),
    ])
    .unwrap();
    let change = api(&url)
        .building_on_verdicts(true)
        .change(&head())
        .unwrap();
    let records: Vec<(&RecordKind, &str, bool)> = change
        .records
        .iter()
        .map(|record| (&record.kind, record.sha.as_str(), record.comment.is_some()))
        .collect();
    assert_eq!(
        records,
        [
            (&RecordKind::Verdict(Verdict::Fail), second.as_str(), false),
            (&RecordKind::Verdict(Verdict::Pass), first.as_str(), false),
            (&RecordKind::Checks { passed: true }, head().as_str(), true),
        ]
    );
    assert_eq!(
        change.last_verified().map(Sha::as_str),
        Some(first.as_str())
    );
    assert_eq!(change.span.unwrap().commits, 3);
    let heard = heard.join().unwrap();
    assert_eq!(heard.len(), 3);
    assert!(heard[1].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/main...{}?per_page=100&page=1 http/1.1\r\n",
        head()
    )));
    let asked = sent(&heard[2])["query"].as_str().unwrap().to_owned();
    assert!(
        asked.contains(&format!(
            "c0: object(oid: \"{first}\") {{ ...before }} c1: object(oid: \"{second}\") {{ ...before }}"
        )),
        "{asked}"
    );

    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", through),
        ("200 OK", own(&[&passed_later, &passed_later])),
    ])
    .unwrap();
    let unreadable = api(&url)
        .building_on_verdicts(true)
        .change(&head())
        .unwrap_err();
    assert_eq!(
        unreadable.0,
        format!(
            "GitHub's answer about {second}, a commit {} grew from, is not in a shape mergelint knows; the change cannot be judged from part of its records",
            head()
        )
    );
    assert_eq!(heard.join().unwrap().len(), 3);
}

#[test]
fn the_commits_a_commit_grew_from_are_read_ten_at_a_time_and_only_up_to_a_hundred_in_all() {
    let commit = Commit::at(&head());
    let earlier: Vec<String> = (1..=11).map(numbered).collect();
    let mut twelve: Vec<&str> = earlier.iter().map(String::as_str).collect();
    let at_head = head();
    twelve.push(&at_head);
    let mut last = Commit::at(&earlier[10]);
    last.comments = vec![comment(
        "hubot",
        "MEMBER",
        &format!(
            "mergelint-verdict sha={} verdict=PASS by=verifier",
            earlier[10]
        ),
        "10",
    )];
    let first_ten: Vec<Commit> = earlier[..10].iter().map(|sha| Commit::at(sha)).collect();
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        (
            "200 OK",
            compared_through(&"a".repeat(40), &twelve, &["src/list.rs"]),
        ),
        ("200 OK", own(&first_ten.iter().collect::<Vec<_>>())),
        ("200 OK", own(&[&last])),
    ])
    .unwrap();
    let change = api(&url)
        .building_on_verdicts(true)
        .change(&head())
        .unwrap();
    assert_eq!(
        change.last_verified().map(Sha::as_str),
        Some(earlier[10].as_str())
    );
    assert_eq!(heard.join().unwrap().len(), 4);

    let oldest_hundred: Vec<String> = (1..=100).map(numbered).collect();
    let listed: Vec<&str> = oldest_hundred.iter().map(String::as_str).collect();
    let mut a_hundred_and_one: Value = serde_json::from_str(&compared_through(
        &"a".repeat(40),
        &listed,
        &["src/list.rs"],
    ))
    .unwrap();
    a_hundred_and_one["ahead_by"] = json!(101);
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", a_hundred_and_one.to_string()),
    ])
    .unwrap();
    let change = api(&url)
        .building_on_verdicts(true)
        .change(&head())
        .unwrap();
    assert!(change.records.is_empty());
    assert_eq!(change.span.unwrap().commits, 101);
    assert_eq!(heard.join().unwrap().len(), 2);
}

#[test]
fn a_commit_already_in_the_default_branch_is_judged_alone() {
    let (url, heard) = http(vec![
        ("200 OK", Commit::at(&head()).reply()),
        ("200 OK", compared(0, &head(), &[])),
        ("200 OK", commit_files(&["src/list.rs"])),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(change.paths, ["src/list.rs"]);
    assert_eq!(change.span, alone_since_its_parent());
    heard.join().unwrap();
}

#[test]
fn a_commit_with_no_parent_is_judged_alone_and_runs_since_nothing() {
    let mut first = Commit::at(&head());
    first.parent = None;
    let (url, heard) = http(vec![
        ("200 OK", first.reply()),
        ("200 OK", compared(1, &"c".repeat(40), &[])),
        ("200 OK", commit_files(&["README.md"])),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(
        change.span,
        Some(Span {
            base: None,
            commits: 1
        })
    );
    heard.join().unwrap();
}

#[test]
fn a_range_with_as_many_files_as_the_forge_will_list_is_not_judged_from_part_of_them() {
    let names: Vec<String> = (0..300)
        .map(|index| format!("src/file{index}.rs"))
        .collect();
    let listed: Vec<&str> = names.iter().map(String::as_str).collect();
    let (url, heard) = http(vec![
        ("200 OK", Commit::at(&head()).reply()),
        ("200 OK", compared(40, &"a".repeat(40), &listed)),
    ])
    .unwrap();
    assert_eq!(
        api(&url).change(&head()).unwrap_err().0,
        format!(
            "the 40 commits up to {} change 300 files or more, which is as many as GitHub lists between two commits; open a pull request to have all of them judged",
            head()
        )
    );
    heard.join().unwrap();
}

#[test]
fn a_pull_request_says_how_many_commits_it_is() {
    let mut pull = Pull::at(&head());
    pull.commits = 4;
    let (url, heard) = http(vec![("200 OK", pull.reply())]).unwrap();
    let span = api(&url).change("7").unwrap().span.unwrap();
    assert_eq!((span.base, span.commits), (None, 4));
    heard.join().unwrap();
}

#[test]
fn a_branch_names_the_repositorys_own_pull_request_never_one_opened_from_a_fork() {
    let (url, heard) = http(vec![
        (
            "200 OK",
            branches(
                "patch-1",
                &[(30, true), (29, true), (7, false), (3, false)],
                None,
            ),
        ),
        ("200 OK", Pull::at(&head()).reply()),
        ("200 OK", branches("patch-1", &[(30, true)], None)),
    ])
    .unwrap();
    let api = api(&url);
    api.change("patch-1").unwrap();
    let error = api.change("patch-1").unwrap_err().0;
    assert!(
        error.contains("was opened from a branch of that name in the repository itself"),
        "{error}"
    );
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[1])["variables"]["number"], 7);
}

#[test]
fn a_pull_request_stacked_on_another_branch_does_not_stand_in_for_the_commit() {
    let mut commit = Commit::at(&head());
    commit.pulls = vec![(
        21,
        head(),
        "acme/widgets".to_owned(),
        "feature/part-one".to_owned(),
    )];
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        (
            "200 OK",
            compared(20, &"a".repeat(40), &["src/list.rs", "db/001.sql"]),
        ),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(change.paths, ["src/list.rs", "db/001.sql"]);
    assert_eq!(change.span.unwrap().commits, 20);
    assert_eq!(heard.join().unwrap().len(), 2);
}

#[test]
fn a_default_branch_or_a_branch_with_marks_in_its_name_is_asked_for_safely() {
    let mut commit = Commit::at(&head());
    commit.default_branch = Some("fix/#141405 100%".to_owned());
    let marked = "fix/#12&100%";
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", alone()),
        ("200 OK", commit_files(&["src/list.rs"])),
        ("200 OK", branch(marked, Some(7))),
        ("200 OK", Pull::at(&head()).reply()),
    ])
    .unwrap();
    let api = api(&url);
    api.change(&head()).unwrap();
    api.change(marked).unwrap();
    let heard = heard.join().unwrap();
    assert!(
        heard[1].head.starts_with(&format!(
            "get /repos/acme/widgets/compare/fix/%23141405%20100%25...{}?per_page=1&page=1 http/1.1\r\n",
            head()
        )),
        "{}",
        heard[1].head
    );
    assert_eq!(sent(&heard[3])["variables"]["branch"], marked);
}

#[test]
fn a_commit_with_no_history_in_common_with_the_default_branch_is_judged_alone() {
    let unrelated = json!({ "message": "No common ancestor between main and gh-pages." });
    let (url, heard) = http(vec![
        ("200 OK", Commit::at(&head()).reply()),
        ("404 Not Found", unrelated.to_string()),
        ("200 OK", commit_files(&["index.html"])),
    ])
    .unwrap();
    let change = api(&url).change(&head()).unwrap();
    assert_eq!(change.paths, ["index.html"]);
    assert_eq!(change.span, alone_since_its_parent());
    heard.join().unwrap();
}

#[test]
fn a_comparison_that_fails_or_is_not_in_a_known_shape_is_an_error_not_a_narrower_judgement() {
    let cases = [
        ("404 Not Found", json!({ "message": "Not Found" })),
        ("200 OK", json!({ "status": "ahead" })),
        ("200 OK", json!({ "ahead_by": 3 })),
    ];
    for (status, reply) in cases {
        let (url, heard) = http(vec![
            ("200 OK", Commit::at(&head()).reply()),
            (status, reply.to_string()),
        ])
        .unwrap();
        let error = api(&url).change(&head()).unwrap_err().0;
        assert!(
            error.starts_with("GitHub did not accept the request: Not Found (HTTP 404)")
                || error.contains("is not in a shape mergelint knows"),
            "{error}"
        );
        heard.join().unwrap();
    }
}

#[test]
fn the_token_is_mentioned_only_when_github_refuses_it() {
    let (url, heard) = http(vec![
        (
            "403 Forbidden",
            json!({ "message": "Resource not accessible" }).to_string(),
        ),
        ("500 Internal Server Error", "oops".to_owned()),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.change("7").unwrap_err().0,
        "GitHub did not accept the request: Resource not accessible (HTTP 403); the token is read from GITHUB_TOKEN or GH_TOKEN"
    );
    assert_eq!(
        api.change("7").unwrap_err().0,
        "GitHub did not accept the request: no reason given (HTTP 500)"
    );
    heard.join().unwrap();
}

#[test]
fn a_repositorys_own_pull_request_is_found_behind_a_page_of_forks_under_the_same_name() {
    let forks: Vec<(u64, bool)> = (0..100).map(|index| (9000 - index, true)).collect();
    let (url, heard) = http(vec![
        ("200 OK", branches("trunk", &forks, Some("c1"))),
        (
            "200 OK",
            branches("trunk", &[(7190, true), (7188, false)], None),
        ),
        ("200 OK", Pull::at(&head()).reply()),
    ])
    .unwrap();
    api(&url).change("trunk").unwrap();
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[1])["variables"]["after"], "c1");
    assert_eq!(sent(&heard[2])["variables"]["number"], 7188);
}

#[test]
fn a_name_that_cannot_be_a_branch_is_refused_before_anything_is_asked() {
    let api = api("http://127.0.0.1:9");
    for name in [
        "",
        " ",
        ":",
        "::",
        "acme:main",
        "two words",
        "-x",
        "a?b",
        "tab\there",
    ] {
        let error = api.change(name).unwrap_err().0;
        assert_eq!(
            error,
            format!(
                "\"{name}\" names no change: it is not a pull request number, a full commit hash or a URL, and it cannot be the name of a branch"
            )
        );
        assert!(api.write(name, "a record").is_err(), "{name}");
    }
}

#[test]
fn a_pull_request_from_another_branch_is_never_taken_for_the_one_asked_for() {
    let (url, heard) = http(vec![(
        "200 OK",
        branches("main", &[(15, false), (14, false)], None),
    )])
    .unwrap();
    let error = api(&url).change("release").unwrap_err().0;
    assert!(
        error.starts_with("release is not a pull request number"),
        "{error}"
    );
    heard.join().unwrap();
}

#[test]
fn a_branch_name_used_by_more_pull_requests_than_are_read_asks_for_a_number() {
    let forks: Vec<(u64, bool)> = (0..100).map(|index| (9000 - index, true)).collect();
    let replies = (0..10)
        .map(|_| ("200 OK", branches("patch-1", &forks, Some("next"))))
        .collect();
    let (url, heard) = http(replies).unwrap();
    assert_eq!(
        api(&url).change("patch-1").unwrap_err().0,
        "more than 1000 pull requests were opened under the branch name patch-1, none of the newest from the repository itself; name the pull request by its number"
    );
    assert_eq!(heard.join().unwrap().len(), 10);
}

#[test]
fn an_answer_with_nothing_in_it_is_an_error_not_an_absence() {
    let (url, heard) = http(vec![
        ("200 OK", String::new()),
        ("201 Created", String::new()),
        (
            "404 Not Found",
            json!({ "message": "Not Found" }).to_string(),
        ),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.change("7").unwrap_err().0,
        "GitHub's answer is empty or not JSON"
    );
    assert!(api.write("7", "a record").is_err());
    assert_eq!(
        api.change("7").unwrap_err().0,
        "GitHub did not accept the request: Not Found (HTTP 404); so does a private repository this request may not see"
    );
    heard.join().unwrap();
}

const MOVED: [(&str, Option<&str>); 2] = [
    ("docs/guide.md", Some("src/guide.rs")),
    ("docs/commands.md", None),
];
const TOUCHED: [&str; 3] = ["docs/guide.md", "docs/commands.md", "src/guide.rs"];

#[test]
fn the_path_a_renamed_file_had_before_is_one_of_the_paths_a_commit_touches() {
    let mut alone = Commit::at(&head());
    alone.changed_files = Some(2);
    let (url, heard) = http(vec![
        ("200 OK", alone.reply()),
        ("200 OK", compared(1, &"a".repeat(40), &[])),
        ("200 OK", commit_files_moved(&MOVED)),
    ])
    .unwrap();
    assert_eq!(api(&url).change(&head()).unwrap().paths, TOUCHED);
    heard.join().unwrap();
    let (url, heard) = http(vec![
        ("200 OK", Commit::at(&head()).reply()),
        ("200 OK", compared_moved(3, &"a".repeat(40), &MOVED)),
    ])
    .unwrap();
    assert_eq!(api(&url).change(&head()).unwrap().paths, TOUCHED);
    heard.join().unwrap();
}

#[test]
fn the_path_a_renamed_file_had_before_is_one_of_the_paths_a_pull_request_touches() {
    let mut pull = Pull::at(&head());
    pull.files = vec!["docs/commands.md".to_owned()];
    pull.renamed = vec!["docs/guide.md".to_owned()];
    let (url, heard) = http(vec![
        ("200 OK", pull.reply()),
        ("200 OK", pull_files(&MOVED)),
    ])
    .unwrap();
    let mut paths = api(&url).change("7").unwrap().paths;
    paths.sort();
    assert_eq!(paths, ["docs/commands.md", "docs/guide.md", "src/guide.rs"]);
    let heard = heard.join().unwrap();
    assert!(
        heard[1]
            .head
            .starts_with("get /repos/acme/widgets/pulls/7/files?per_page=100&page=1 http/1.1\r\n")
    );
    let asked = sent(&heard[0])["query"].as_str().unwrap().to_owned();
    assert!(asked.contains("nodes { path changeType }"), "{asked}");
}

#[test]
fn a_renamed_file_the_forge_gives_no_old_path_for_stops_the_judgement() {
    let mut pull = Pull::at(&head());
    pull.renamed = vec!["docs/guide.md".to_owned()];
    let unnamed = [("docs/guide.md", None)];
    let (url, heard) = http(vec![
        ("200 OK", pull.reply()),
        ("200 OK", pull_files(&unnamed)),
    ])
    .unwrap();
    assert_eq!(
        api(&url).change("7").unwrap_err().0,
        "the pull request 7 renames files and GitHub does not say from what; it cannot be judged from part of its paths"
    );
    heard.join().unwrap();
}

#[test]
fn the_file_a_copy_was_made_from_is_not_a_path_the_change_touches() {
    let copied = json!({ "files": [
        { "filename": "docs/guide.md", "previous_filename": "src/guide.rs", "status": "copied" }
    ] });
    let (url, heard) = http(vec![
        ("200 OK", Commit::at(&head()).reply()),
        ("200 OK", compared(1, &"a".repeat(40), &[])),
        ("200 OK", copied.to_string()),
    ])
    .unwrap();
    assert_eq!(api(&url).change(&head()).unwrap().paths, ["docs/guide.md"]);
    heard.join().unwrap();
}

fn at_head() -> Sha {
    Sha::parse(&head()).unwrap()
}

#[test]
fn a_pull_request_is_merged_at_exactly_the_head_that_was_judged() {
    let merged = "e".repeat(40);
    let done =
        json!({ "sha": merged, "merged": true, "message": "Pull Request successfully merged" });
    let (url, heard) = http(vec![
        ("200 OK", done.to_string()),
        ("200 OK", done.to_string()),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.land(
            "7",
            &at_head(),
            &mergelint_ports::Merging {
                method: Some("squash"),
                ..mergelint_ports::Merging::default()
            }
        )
        .unwrap()
        .as_str(),
        merged
    );
    assert_eq!(
        api.land("#7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap()
            .as_str(),
        merged
    );
    let heard = heard.join().unwrap();
    assert!(
        heard[0]
            .head
            .starts_with("put /repos/acme/widgets/pulls/7/merge http/1.1\r\n")
    );
    assert_eq!(
        sent(&heard[0]),
        json!({ "sha": head(), "merge_method": "squash" })
    );
    assert_eq!(sent(&heard[1]), json!({ "sha": head() }));
}

#[test]
fn a_pull_request_the_forge_does_not_merge_is_not_reported_as_landed() {
    let moved = json!({ "message": "Head branch was modified. Review and try the merge again." });
    let unmerged = json!({ "merged": false, "message": "Pull Request is not mergeable" });
    let unnamed = json!({ "merged": true });
    let open = json!({ "data": { "repository": { "pullRequest": {
        "merged": false, "headRefOid": head(), "mergeCommit": null
    } } } });
    let (url, heard) = http(vec![
        ("409 Conflict", moved.to_string()),
        ("200 OK", open.to_string()),
        ("200 OK", unmerged.to_string()),
        ("200 OK", unnamed.to_string()),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        "GitHub did not accept the request: Head branch was modified. Review and try the merge again. (HTTP 409); the pull request 7 is not merged"
    );
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        "GitHub did not merge the pull request 7: Pull Request is not mergeable"
    );
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        "GitHub took the request and did not say which commit the change landed as; it may be landed all the same, and nothing was recorded on it"
    );
    heard.join().unwrap();
}

#[test]
fn a_commit_lands_by_moving_the_default_branch_forward_to_it_and_never_by_force() {
    let branch = json!({ "data": { "repository": { "defaultBranchRef": {
        "name": "release/2", "target": { "oid": "f".repeat(40) }
    } } } });
    let moved = json!({ "ref": "refs/heads/release/2", "object": { "sha": head() } });
    let behind = json!({ "message": "Update is not a fast forward" });
    let (url, heard) = http(vec![
        ("200 OK", branch.to_string()),
        ("200 OK", moved.to_string()),
        ("200 OK", branch.to_string()),
        ("422 Unprocessable Entity", behind.to_string()),
        ("200 OK", branch.to_string()),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.land(
            &head(),
            &at_head(),
            &mergelint_ports::Merging {
                method: Some("squash"),
                ..mergelint_ports::Merging::default()
            }
        )
        .unwrap(),
        at_head()
    );
    assert_eq!(
        api.land(&head(), &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        format!(
            "GitHub did not accept the request: Update is not a fast forward (HTTP 422); release/2 is at {}, not at {}",
            "f".repeat(40),
            head()
        )
    );
    let other = Sha::parse(&"c".repeat(40)).unwrap();
    assert_eq!(
        api.land(&head(), &other, &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        format!(
            "{} names the commit {}, and the change that was judged is at {other}",
            head(),
            head()
        )
    );
    let heard = heard.join().unwrap();
    assert!(
        heard[1]
            .head
            .starts_with("patch /repos/acme/widgets/git/refs/heads/release/2 http/1.1\r\n")
    );
    assert_eq!(sent(&heard[1]), json!({ "sha": head(), "force": false }));
    assert_eq!(heard.len(), 5);
}

#[test]
fn a_landing_whose_answer_is_lost_is_read_back_and_counts_when_the_change_is_in() {
    let lost = json!({ "message": "We couldn't respond to your request in time." });
    let merged_as = "d".repeat(40);
    let merged = json!({ "data": { "repository": { "pullRequest": {
        "merged": true, "headRefOid": head(), "mergeCommit": { "oid": merged_as }
    } } } });
    let main_at = |oid: &str| {
        json!({ "data": { "repository": { "defaultBranchRef": {
            "name": "main", "target": { "oid": oid }
        } } } })
        .to_string()
    };
    let (url, heard) = http(vec![
        ("504 Gateway Timeout", lost.to_string()),
        ("200 OK", merged.to_string()),
        ("200 OK", main_at(&"a".repeat(40))),
        ("504 Gateway Timeout", lost.to_string()),
        ("200 OK", main_at(&head())),
        ("504 Gateway Timeout", lost.to_string()),
        ("502 Bad Gateway", lost.to_string()),
    ])
    .unwrap();
    let api = api(&url);
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap(),
        Sha::parse(&merged_as).unwrap()
    );
    assert_eq!(
        api.land(&head(), &at_head(), &mergelint_ports::Merging::default())
            .unwrap(),
        at_head()
    );
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        "GitHub did not accept the request: We couldn't respond to your request in time. (HTTP 504); whether the pull request 7 is merged could not be read either (GitHub did not accept the request: We couldn't respond to your request in time. (HTTP 502)), so it may be landed: look before landing it again"
    );
    assert_eq!(heard.join().unwrap().len(), 7);
}

#[test]
fn a_change_in_another_repository_or_on_another_host_is_not_landed_or_marked_ready_from_this_one() {
    let api = api("http://127.0.0.1:9");
    let commit = format!("https://github.com/elsewhere/widgets/commit/{}", head());
    for (reference, there) in [
        (
            "https://github.com/elsewhere/widgets/pull/7",
            "github.com/elsewhere/widgets",
        ),
        (
            "https://github.com/acme/gadgets/pull/7",
            "github.com/acme/gadgets",
        ),
        (
            "https://gitlab.com/acme/widgets/pull/7",
            "gitlab.com/acme/widgets",
        ),
        (
            "https://octo@ghe.example.com:8443/acme/widgets/pull/7",
            "ghe.example.com/acme/widgets",
        ),
        (commit.as_str(), "github.com/elsewhere/widgets"),
    ] {
        let refused = format!(
            "{reference} is in {there}, and this is github.com/acme/widgets; mergelint lands a change or marks it ready only from its own repository, by the mergelint.toml that is there"
        );
        assert_eq!(api.admits(reference).unwrap_err().0, refused);
        assert_eq!(
            api.land(reference, &at_head(), &mergelint_ports::Merging::default())
                .unwrap_err()
                .0,
            refused
        );
        assert_eq!(api.ready(reference, &at_head()).unwrap_err().0, refused);
    }
    for own in ["7", "#7", "fix/flicker", &head()] {
        assert_eq!(api.admits(own), Ok(()), "{own}");
    }
    let elsewhere = Github::with_token(
        Endpoints::from(Some("http://127.0.0.1:9"), None),
        "secret-token",
        Some("acme/widgets"),
        "mergelint",
        &[],
    )
    .unwrap()
    .on("ghe.example.com");
    assert_eq!(
        elsewhere.admits("https://GHE.example.com/Acme/widgets/pull/7"),
        Ok(())
    );
    assert!(
        elsewhere
            .admits("https://github.com/acme/widgets/pull/7")
            .is_err()
    );
    let nowhere = Github::with_token(
        Endpoints::from(Some("http://127.0.0.1:9"), None),
        "secret-token",
        None,
        "mergelint",
        &[],
    )
    .unwrap();
    for reference in ["7", "https://github.com/acme/widgets/pull/7"] {
        assert_eq!(
            nowhere
                .land(reference, &at_head(), &mergelint_ports::Merging::default())
                .unwrap_err()
                .0,
            format!(
                "mergelint cannot tell which repository this is, so it cannot tell that {reference} is in it; set GITHUB_REPOSITORY to owner/name, or add an origin remote"
            )
        );
    }
}

#[test]
fn a_change_named_by_its_own_repositorys_address_is_landed_whatever_the_letter_case() {
    let merged = "e".repeat(40);
    let done = json!({ "sha": merged, "merged": true });
    let (url, heard) = http(vec![("200 OK", done.to_string())]).unwrap();
    assert_eq!(
        api(&url)
            .land(
                "https://github.com/Acme/Widgets/pull/7",
                &at_head(),
                &mergelint_ports::Merging::default()
            )
            .unwrap()
            .as_str(),
        merged
    );
    heard.join().unwrap();
}

#[test]
fn what_changed_since_a_commit_is_asked_of_the_forge_and_told_only_when_that_commit_lies_behind() {
    let earlier = Sha::parse(&"a".repeat(40)).unwrap();
    let diverged = json!({
        "status": "diverged",
        "ahead_by": 2,
        "behind_by": 1,
        "merge_base_commit": { "sha": "c".repeat(40) },
        "files": []
    });
    let many: Vec<String> = (0..300)
        .map(|index| format!("src/file{index}.rs"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let (url, heard) = http(vec![
        ("200 OK", Pull::at(&head()).reply()),
        ("200 OK", compared_moved(2, earlier.as_str(), &MOVED)),
        ("200 OK", diverged.to_string()),
        (
            "404 Not Found",
            json!({ "message": "Not Found" }).to_string(),
        ),
        ("200 OK", compared(2, earlier.as_str(), &many)),
        (
            "502 Bad Gateway",
            json!({ "message": "Server Error" }).to_string(),
        ),
        ("200 OK", json!({ "ahead_by": 2, "files": [] }).to_string()),
        (
            "200 OK",
            json!({ "status": "ahead", "ahead_by": 2 }).to_string(),
        ),
    ])
    .unwrap();
    let api = api(&url);
    let change = api.change("7").unwrap();
    let delta = api.since("7", &change, &earlier).unwrap().unwrap();
    assert_eq!(delta.after, earlier);
    assert_eq!(delta.commits, 2);
    assert_eq!(
        delta.paths,
        ["docs/guide.md", "src/guide.rs", "docs/commands.md"]
    );
    assert_eq!(api.since("7", &change, &earlier).unwrap(), None);
    assert_eq!(api.since("7", &change, &earlier).unwrap(), None);
    assert_eq!(api.since("7", &change, &earlier).unwrap(), None);
    assert!(api.since("7", &change, &earlier).is_err());
    for _ in ["no status", "no files"] {
        assert_eq!(
            api.since("7", &change, &earlier).unwrap_err().0,
            format!(
                "GitHub's comparison of {earlier} with {} is not in a shape mergelint knows; the commit cannot be judged",
                head()
            )
        );
    }
    let heard = heard.join().unwrap();
    assert!(heard[1].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/{earlier}...{}?per_page=1&page=1 http/1.1\r\n",
        head()
    )));
}

#[test]
fn the_rules_are_the_whole_of_mergelint_toml_on_the_default_branch_or_none_when_it_has_none() {
    let file = |text: &str, truncated: bool| {
        json!({ "data": { "repository": { "object": {
            "text": text, "isTruncated": truncated, "isBinary": false
        } } } })
        .to_string()
    };
    let none = json!({ "data": { "repository": { "object": null } } }).to_string();
    let (url, heard) = http(vec![
        ("200 OK", file("extends = []\n", false)),
        ("200 OK", none),
        ("200 OK", file("extends = [", true)),
    ])
    .unwrap();
    let github = api(&url);
    assert_eq!(github.rules().unwrap().as_deref(), Some("extends = []\n"));
    assert_eq!(github.rules().unwrap(), None);
    assert!(
        github
            .rules()
            .unwrap_err()
            .0
            .contains("did not give the whole of mergelint.toml")
    );
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[0])["variables"]["expression"],
        "HEAD:mergelint.toml"
    );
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
            .rules()
            .unwrap_err()
            .0
            .starts_with("mergelint cannot tell which repository this is")
    );
}

#[test]
fn a_pull_request_says_whether_it_is_a_draft_its_labels_and_where_it_merges_and_all_of_its_labels_are_read()
 {
    let mut pull = Pull::at(&head());
    pull.draft = true;
    pull.labels = vec!["hold".to_owned()];
    pull.into = "feature/search".to_owned();
    let mut cut: Value = serde_json::from_str(&pull.reply()).unwrap();
    cut["data"]["repository"]["pullRequest"]["labels"]["totalCount"] = json!(101);
    let (url, _) = http(vec![("200 OK", pull.reply()), ("200 OK", cut.to_string())]).unwrap();
    let github = api(&url);
    let proposed = github.change("7").unwrap().proposed;
    assert!(proposed.draft);
    assert_eq!(proposed.labels, ["hold"]);
    assert_eq!(proposed.into.as_deref(), Some("feature/search"));
    assert_eq!(proposed.default_branch.as_deref(), Some("main"));
    assert_eq!(
        github.change("7").unwrap_err().0,
        "7 has more labels than GitHub listed; it cannot be judged from part of them"
    );
}

#[test]
fn a_draft_pull_request_is_marked_ready_at_the_head_that_was_judged_and_only_then() {
    let at = |head: &str, draft: bool| {
        json!({ "data": { "repository": { "pullRequest": {
            "id": "PR_7", "isDraft": draft, "headRefOid": head
        } } } })
        .to_string()
    };
    let marked = json!({ "data": { "markPullRequestReadyForReview": { "pullRequest": { "isDraft": false } } } }).to_string();
    let judged = Sha::parse(&head()).unwrap();
    let (url, heard) = http(vec![("200 OK", at(&head(), true)), ("200 OK", marked)]).unwrap();
    api(&url).ready("7", &judged).unwrap();
    let heard = heard.join().unwrap();
    assert!(
        sent(&heard[1])["query"]
            .as_str()
            .unwrap()
            .contains("markPullRequestReadyForReview")
    );
    assert_eq!(sent(&heard[1])["variables"]["id"], "PR_7");
    let (url, heard) = http(vec![("200 OK", at(&"f".repeat(40), true))]).unwrap();
    assert!(
        api(&url)
            .ready("7", &judged)
            .unwrap_err()
            .0
            .contains("is no longer at")
    );
    assert_eq!(heard.join().unwrap().len(), 1);
    let (url, heard) = http(vec![("200 OK", at(&head(), false))]).unwrap();
    api(&url).ready("7", &judged).unwrap();
    assert_eq!(heard.join().unwrap().len(), 1);
    let (url, _) = http(Vec::new()).unwrap();
    assert!(
        api(&url)
            .ready(&head(), &judged)
            .unwrap_err()
            .0
            .contains("only a pull request can be a draft")
    );
}

#[test]
fn a_read_back_that_finds_another_head_merged_or_cannot_say_where_the_branch_is_lands_nothing() {
    let lost = json!({ "message": "timeout" });
    let pull = |head: &str, merged_as: Value| {
        json!({ "data": { "repository": { "pullRequest": {
            "merged": true, "headRefOid": head, "mergeCommit": merged_as
        } } } })
        .to_string()
    };
    let main_at = |target: Value| {
        json!({ "data": { "repository": { "defaultBranchRef": {
            "name": "main", "target": target
        } } } })
        .to_string()
    };
    let (url, heard) = http(vec![
        ("504 Gateway Timeout", lost.to_string()),
        (
            "200 OK",
            pull(&"e".repeat(40), json!({ "oid": "d".repeat(40) })),
        ),
        ("504 Gateway Timeout", lost.to_string()),
        ("200 OK", pull(&head(), Value::Null)),
        ("200 OK", main_at(json!({ "oid": "a".repeat(40) }))),
        ("504 Gateway Timeout", lost.to_string()),
        ("502 Bad Gateway", lost.to_string()),
        ("200 OK", main_at(json!({ "oid": "a".repeat(40) }))),
        ("504 Gateway Timeout", lost.to_string()),
        ("200 OK", main_at(Value::Null)),
    ])
    .unwrap();
    let api = api(&url);
    let refused = "GitHub did not accept the request: timeout (HTTP 504)";
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        format!(
            "{refused}; the pull request 7 is merged, at {}, not at {}, the head that was judged",
            "e".repeat(40),
            head()
        )
    );
    assert_eq!(
        api.land("7", &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        format!(
            "{refused}; the pull request 7 is merged at {}, and GitHub did not say which commit it landed as; nothing was recorded on it",
            head()
        )
    );
    assert_eq!(
        api.land(&head(), &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        format!(
            "{refused}; whether the default branch moved could not be read either (GitHub did not accept the request: timeout (HTTP 502)), so it may be landed: look before landing it again"
        )
    );
    assert_eq!(
        api.land(&head(), &at_head(), &mergelint_ports::Merging::default())
            .unwrap_err()
            .0,
        format!(
            "{refused}; whether the default branch moved could not be read either (GitHub did not say where it is), so it may be landed: look before landing it again"
        )
    );
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[1])["variables"],
        json!({ "owner": "acme", "name": "widgets", "number": 7 })
    );
    assert!(
        sent(&heard[1])["query"]
            .as_str()
            .unwrap()
            .contains("mergeCommit")
    );
    assert_eq!(
        sent(&heard[9])["variables"],
        json!({ "owner": "acme", "name": "widgets" })
    );
    assert_eq!(heard.len(), 10);
}

#[test]
fn a_pull_request_lands_with_the_title_and_message_it_is_given() {
    use mergelint_ports::Title;
    let merged = json!({ "merged": true, "sha": "e".repeat(40) });
    let (url, heard) = http(vec![
        ("200 OK", merged.to_string()),
        ("200 OK", merged.to_string()),
    ])
    .unwrap();
    for title in [
        Title::Change("fix(list): stop the flicker"),
        Title::Given("fix: stop the flicker"),
    ] {
        api(&url)
            .land(
                "7",
                &at_head(),
                &mergelint_ports::Merging {
                    method: Some("squash"),
                    title: Some(title),
                    message: Some(
                        "It flickered.\n\nMergelint-Record: mergelint-checks sha=b result=pass",
                    ),
                },
            )
            .unwrap();
    }
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[0]),
        json!({
            "sha": head(),
            "merge_method": "squash",
            "commit_title": "fix(list): stop the flicker (#7)",
            "commit_message": "It flickered.\n\nMergelint-Record: mergelint-checks sha=b result=pass"
        })
    );
    assert_eq!(
        sent(&heard[1])["commit_title"],
        "fix: stop the flicker",
        "a title given is sent as it is, without the number"
    );
}

#[test]
fn the_rules_at_a_commit_are_read_from_that_commit() {
    let blob = json!({ "data": { "repository": { "object": {
        "text": "extends = []\n", "isTruncated": false, "isBinary": false
    } } } });
    let (url, heard) = http(vec![("200 OK", blob.to_string())]).unwrap();
    let at = Sha::parse(&head()).unwrap();
    assert_eq!(
        api(&url).rules_at(&at).unwrap().as_deref(),
        Some("extends = []\n")
    );
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[0])["variables"]["expression"],
        format!("{}:mergelint.toml", head())
    );
}

#[test]
fn a_pull_request_opened_by_an_account_that_may_not_write_comes_from_outside_unless_it_is_a_writer()
{
    let outside = |opener: &str, association: &str| {
        let mut pull = Pull::at(&head());
        pull.opened_by = opener.to_owned();
        pull.association = association.to_owned();
        let (url, _) = http(vec![("200 OK", pull.reply())]).unwrap();
        api(&url).change("7").unwrap().proposed.from_outside
    };
    assert!(outside("stranger", "CONTRIBUTOR"));
    assert!(outside("stranger", "NONE"));
    assert!(!outside("octo", "MEMBER"));
    assert!(!outside("octo", "OWNER"));
    assert!(!outside("octo", "COLLABORATOR"));
    assert!(!outside("our-bot", "NONE"));
    let pull = Pull::at(&head());
    let mut unsaid: Value = serde_json::from_str(&pull.reply()).unwrap();
    unsaid["data"]["repository"]["pullRequest"]["authorAssociation"] = Value::Null;
    let (url, _) = http(vec![("200 OK", unsaid.to_string())]).unwrap();
    assert!(api(&url).change("7").unwrap().proposed.from_outside);
}

#[test]
fn an_approval_of_a_commit_that_is_gone_is_left_out_and_the_rest_are_read() {
    let mut pull = Pull::at(&head());
    pull.reviews = vec![
        json!({ "state": "APPROVED", "author": { "login": "bob" }, "commit": null }),
        json!({ "state": "APPROVED", "author": { "login": "alice" }, "commit": { "oid": head() } }),
    ];
    let (url, _) = http(vec![("200 OK", pull.reply())]).unwrap();
    let approvals = api(&url).change("7").unwrap().proposed.approvals;
    assert_eq!(
        approvals,
        [mergelint_model::Approval {
            by: "alice".to_owned(),
            at: Sha::parse(&head()).unwrap()
        }]
    );
}

#[test]
fn how_many_commits_of_the_default_branch_a_head_lacks_is_read_from_a_comparison() {
    let (url, heard) = http(vec![
        ("200 OK", Pull::at(&head()).reply()),
        (
            "200 OK",
            json!({ "status": "diverged", "ahead_by": 1, "behind_by": 3 }).to_string(),
        ),
        ("200 OK", json!({ "status": "diverged" }).to_string()),
    ])
    .unwrap();
    let github = api(&url);
    let mut change = github.change("7").unwrap();
    assert_eq!(github.behind("7", &change), Ok(3));
    change.proposed.default_branch = None;
    assert_eq!(
        github.behind("7", &change).unwrap_err().0,
        format!(
            "GitHub's comparison of HEAD with {} is not in a shape mergelint knows; the commit cannot be judged",
            head()
        )
    );
    let heard = heard.join().unwrap();
    assert!(
        heard[1].head.starts_with(&format!(
            "get /repos/acme/widgets/compare/main...{}?per_page=1&page=1 http/1.1\r\n",
            head()
        )),
        "{}",
        heard[1].head
    );
    assert!(heard[2].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/head...{}?per_page=1&page=1 http/1.1\r\n",
        head()
    )));
}

#[test]
fn the_lines_a_pull_request_adds_and_removes_are_read_from_its_files_and_one_left_out_says_so() {
    let page = |files: Value| ("200 OK", files.to_string());
    let (url, heard) = http(vec![
        ("200 OK", Pull::at(&head()).reply()),
        page(json!([
            { "filename": "src/list.rs", "status": "modified", "changes": 2, "patch": "@@ -1 +1 @@\n-    #[test]\n+    #[ignore]" },
            { "filename": "logo.png", "status": "added", "changes": 0 },
            { "filename": "src/huge.rs", "status": "modified", "changes": 40000 }
        ])),
        page(json!({ "message": "Not a list" })),
    ])
    .unwrap();
    let github = api(&url);
    let change = github.change("7").unwrap();
    let lines = github.lines("7", &change).unwrap();
    assert_eq!(
        lines,
        [
            mergelint_model::FileLines {
                path: "src/list.rs".to_owned(),
                added: vec!["    #[ignore]".to_owned()],
                removed: vec!["    #[test]".to_owned()],
                left_out: false,
            },
            mergelint_model::FileLines {
                path: "logo.png".to_owned(),
                added: Vec::new(),
                removed: Vec::new(),
                left_out: false,
            },
            mergelint_model::FileLines::left_out("src/huge.rs"),
        ]
    );
    assert_eq!(
        github.lines("7", &change).unwrap_err().0,
        "GitHub's list of the files of the pull request 7 is not in a shape mergelint knows"
    );
    let heard = heard.join().unwrap();
    assert!(
        heard[1]
            .head
            .starts_with("get /repos/acme/widgets/pulls/7/files?per_page=100&page=1 http/1.1\r\n")
    );
}

#[test]
fn the_lines_a_commit_adds_are_read_from_its_comparison_with_its_base() {
    let mut commit = Commit::at(&head());
    commit.changed_files = Some(1);
    let base = "9".repeat(40);
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", alone()),
        ("200 OK", commit_files(&["list_test.go"])),
        ("200 OK", commit.reply()),
        (
            "200 OK",
            json!({ "status": "ahead", "files": [
                { "filename": "list_test.go", "changes": 1, "patch": "@@ -3,0 +4 @@\n+\tt.Skip(\"later\")" }
            ] })
            .to_string(),
        ),
    ])
    .unwrap();
    let github = api(&url);
    let change = github.change(&head()).unwrap();
    assert_eq!(
        github.lines(&head(), &change).unwrap(),
        [mergelint_model::FileLines {
            path: "list_test.go".to_owned(),
            added: vec!["\tt.Skip(\"later\")".to_owned()],
            removed: Vec::new(),
            left_out: false,
        }]
    );
    let heard = heard.join().unwrap();
    assert!(heard[4].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/{base}...{}?per_page=1&page=1 http/1.1\r\n",
        head()
    )));
}

#[test]
fn the_lines_of_a_commit_that_heads_a_pull_request_are_the_pull_requests() {
    let mut commit = Commit::at(&head());
    commit.pulls = vec![(7, head(), "acme/widgets".to_owned(), "main".to_owned())];
    let (url, heard) = http(vec![
        ("200 OK", commit.reply()),
        ("200 OK", Pull::at(&head()).reply()),
        ("200 OK", commit.reply()),
        (
            "200 OK",
            json!([{ "filename": "src/list.rs", "changes": 1, "patch": "@@ -1,0 +2 @@\n+    #[ignore]" }])
                .to_string(),
        ),
    ])
    .unwrap();
    let github = api(&url);
    let change = github.change(&head()).unwrap();
    assert_eq!(
        github.lines(&head(), &change).unwrap(),
        [mergelint_model::FileLines {
            path: "src/list.rs".to_owned(),
            added: vec!["    #[ignore]".to_owned()],
            removed: Vec::new(),
            left_out: false,
        }]
    );
    let heard = heard.join().unwrap();
    assert!(
        heard[3]
            .head
            .starts_with("get /repos/acme/widgets/pulls/7/files?per_page=100&page=1 http/1.1\r\n")
    );
}
