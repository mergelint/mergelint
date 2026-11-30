use mergelint_adapter_github::{Endpoints, Github};
use mergelint_fakes::github::{
    Commit, Pull, check_run, comment, commit_files, compared, landed, line, no_line, own,
    rest_of_head,
};
use mergelint_fakes::{Heard, http};
use mergelint_model::{Outcome, Sha, Span};
use mergelint_ports::{Merged, MergedSource};
use serde_json::{Value, json};

const HERE: &str = "acme/widgets";

fn sha(digit: char) -> String {
    digit.to_string().repeat(40)
}

fn api(url: &str) -> Github {
    Github::with_token(
        Endpoints::from(Some(url), None),
        "secret-token",
        Some(HERE),
        "mergelint",
        &[],
    )
    .unwrap()
}

fn sent(heard: &Heard) -> Value {
    serde_json::from_str(&heard.body).unwrap()
}

fn asked(heard: &Heard) -> String {
    sent(heard)["query"].as_str().unwrap().to_owned()
}

fn pull(number: u64) -> Pull {
    let mut pull = Pull::at(&sha('f'));
    pull.number = number;
    pull
}

fn pushed(digit: char, parent: Option<char>) -> Commit {
    let mut commit = Commit::at(&sha(digit));
    commit.parent = parent.map(sha);
    commit
}

fn recorded_since(digit: char, parent: char, base: char, association: &str) -> Commit {
    let mut commit = pushed(digit, Some(parent));
    let at = sha(digit);
    let since = sha(base);
    commit.comments = vec![
        comment(
            "hubot",
            association,
            &format!("mergelint-checks sha={at} result=pass since={since}"),
            "01",
        ),
        comment(
            "hubot",
            association,
            &format!("mergelint-verdict sha={at} verdict=PASS by=verifier since={since}"),
            "02",
        ),
    ];
    commit
}

fn references(merged: &[Merged]) -> Vec<&str> {
    merged.iter().map(|one| one.reference.as_str()).collect()
}

fn span(base: char, commits: u64) -> Option<Span> {
    Some(Span {
        base: Sha::parse(&sha(base)).ok(),
        commits,
    })
}

#[test]
fn the_default_branch_is_walked_newest_first_as_pull_requests_and_commits_in_one_list() {
    let (a, b, c) = (sha('a'), sha('b'), sha('c'));
    let (url, heard) = http(vec![
        (
            "200 OK",
            line(&[(&a, Some(&b)), (&b, Some(&c)), (&c, None)]),
        ),
        ("200 OK", {
            let mut reply: Value = serde_json::from_str(&landed(
                HERE,
                &[
                    (&a, Some(pull(14).merged_into(HERE))),
                    (&b, None),
                    (&c, Some(pull(13).merged_into(HERE))),
                ],
            ))
            .unwrap();
            reply["data"]["repository"]["c0"]["statusCheckRollup"] = json!({ "state": "FAILURE" });
            reply["data"]["repository"]["c2"]["statusCheckRollup"] = json!({ "state": "SUCCESS" });
            reply.to_string()
        }),
        ("200 OK", own(&[&pushed('b', Some('c'))])),
        ("200 OK", commit_files(&["src/list.rs"])),
    ])
    .unwrap();
    let merged = api(&url).merged(5).unwrap();
    assert_eq!(references(&merged), ["#14", b.as_str(), "#13"]);
    let landed: Vec<(Option<&str>, Option<Outcome>)> = merged
        .iter()
        .map(|merged| (merged.landed_as.as_ref().map(Sha::as_str), merged.landed_ci))
        .collect();
    assert_eq!(
        landed,
        [
            (Some(a.as_str()), Some(Outcome::Failed)),
            (Some(b.as_str()), None),
            (Some(c.as_str()), Some(Outcome::Passed)),
        ]
    );
    assert_eq!(merged[1].title, "fix: stop the flicker");
    let pushed = merged[1].change.as_ref().unwrap();
    assert_eq!(pushed.paths, ["src/list.rs"]);
    assert_eq!(pushed.span, span('c', 1));
    let heard = heard.join().unwrap();
    assert_eq!(
        sent(&heard[0])["variables"],
        json!({ "owner": "acme", "name": "widgets", "from": "HEAD" })
    );
    assert!(
        asked(&heard[0])
            .contains("history(first: 100) { nodes { oid parents(first: 1) { nodes { oid } } } }"),
        "{}",
        asked(&heard[0])
    );
    assert!(
        asked(&heard[1]).contains(&format!(
            "nameWithOwner defaultBranchRef {{ name }} c0: object(oid: \"{a}\") {{ ...landed }} c1: object(oid: \"{b}\") {{ ...landed }} c2: object(oid: \"{c}\") {{ ...landed }} }}"
        )),
        "{}",
        asked(&heard[1])
    );
    assert!(
        asked(&heard[1]).contains(
            "fragment landed on Commit { oid statusCheckRollup { state } associatedPullRequests(first: 5) { nodes { merged mergedAt baseRefName mergeCommit { oid } repository { nameWithOwner } ...pull } } }"
        ),
        "{}",
        asked(&heard[1])
    );
    assert!(
        asked(&heard[2]).contains(
            "fragment own on Commit { oid messageHeadline messageBody changedFilesIfAvailable author { name user { login __typename } } parents(first: 1) { nodes { oid } } ...head }"
        ),
        "{}",
        asked(&heard[2])
    );
    assert!(
        asked(&heard[2]).contains(&format!("{{ c0: object(oid: \"{b}\") {{ ...own }} }}")),
        "{}",
        asked(&heard[2])
    );
    assert!(heard[3].head.starts_with(&format!(
        "get /repos/acme/widgets/commits/{b}?per_page=100&page=1 http/1.1\r\n"
    )));
    assert_eq!(heard.len(), 4);
}

#[test]
fn no_more_is_looked_at_than_the_limit_asks_for() {
    let (a, b, c) = (sha('a'), sha('b'), sha('c'));
    let (url, heard) = http(vec![
        (
            "200 OK",
            line(&[(&a, Some(&b)), (&b, Some(&c)), (&c, None)]),
        ),
        (
            "200 OK",
            landed(HERE, &[(&a, Some(pull(14).merged_into(HERE)))]),
        ),
    ])
    .unwrap();
    assert_eq!(references(&api(&url).merged(1).unwrap()), ["#14"]);
    assert_eq!(heard.join().unwrap().len(), 2);
}

#[test]
fn a_pull_request_that_landed_as_several_commits_is_listed_once() {
    let (a, b, c) = (sha('a'), sha('b'), sha('c'));
    let (url, heard) = http(vec![
        (
            "200 OK",
            line(&[(&a, Some(&b)), (&b, Some(&c)), (&c, None)]),
        ),
        (
            "200 OK",
            landed(
                HERE,
                &[
                    (&a, Some(pull(14).merged_into(HERE))),
                    (&b, Some(pull(14).merged_into(HERE))),
                ],
            ),
        ),
        (
            "200 OK",
            landed(HERE, &[(&c, Some(pull(13).merged_into(HERE)))]),
        ),
    ])
    .unwrap();
    assert_eq!(references(&api(&url).merged(2).unwrap()), ["#14", "#13"]);
    let heard = heard.join().unwrap();
    assert!(asked(&heard[2]).contains(&format!("c0: object(oid: \"{c}\")")));
}

#[test]
fn a_recorded_commit_stands_for_everything_since_the_commit_its_newest_record_names() {
    let (h, m, n, b) = (sha('a'), sha('c'), sha('d'), sha('e'));
    let head = recorded_since('a', 'c', 'e', "MEMBER");
    let (url, heard) = http(vec![
        (
            "200 OK",
            line(&[(&h, Some(&m)), (&m, Some(&n)), (&n, Some(&b)), (&b, None)]),
        ),
        (
            "200 OK",
            landed(HERE, &[(&h, None), (&m, None), (&n, None)]),
        ),
        (
            "200 OK",
            own(&[&head, &pushed('c', Some('d')), &pushed('d', Some('e'))]),
        ),
        ("200 OK", commit_files(&["src/last.rs"])),
        (
            "200 OK",
            compared(
                3,
                &b,
                &["src/first.rs", "db/migrations/1.sql", "src/last.rs"],
            ),
        ),
        (
            "200 OK",
            landed(HERE, &[(&b, Some(pull(5).merged_into(HERE)))]),
        ),
    ])
    .unwrap();
    let merged = api(&url).merged(3).unwrap();
    assert_eq!(references(&merged), [h.as_str(), "#5"]);
    let change = merged[0].change.as_ref().unwrap();
    assert_eq!(
        change.paths,
        ["src/first.rs", "db/migrations/1.sql", "src/last.rs"]
    );
    assert_eq!(change.span, span('e', 3));
    assert_eq!(change.records.len(), 2);
    let heard = heard.join().unwrap();
    assert!(heard[4].head.starts_with(&format!(
        "get /repos/acme/widgets/compare/{b}...{h}?per_page=1&page=1 http/1.1\r\n"
    )));
    assert_eq!(heard.len(), 6);
}

#[test]
fn a_since_that_does_not_lie_behind_the_commit_is_not_believed_and_hides_nothing() {
    let (h, m) = (sha('a'), sha('c'));
    let diverged = json!({
        "status": "diverged",
        "ahead_by": 2,
        "behind_by": 5,
        "merge_base_commit": { "sha": sha('7') },
        "files": [{ "filename": "src/far.rs" }]
    });
    let unknown = json!({ "message": "Not Found" });
    for (status, answer) in [("200 OK", diverged), ("404 Not Found", unknown)] {
        let (url, heard) = http(vec![
            ("200 OK", line(&[(&h, Some(&m)), (&m, None)])),
            ("200 OK", landed(HERE, &[(&h, None), (&m, None)])),
            (
                "200 OK",
                own(&[&recorded_since('a', 'c', 'e', "MEMBER"), &pushed('c', None)]),
            ),
            ("200 OK", commit_files(&["src/last.rs"])),
            (status, answer.to_string()),
            ("200 OK", commit_files(&["src/unverified.rs"])),
        ])
        .unwrap();
        let merged = api(&url).merged(2).unwrap();
        assert_eq!(references(&merged), [h.as_str(), m.as_str()]);
        let believed = merged[0].change.as_ref().unwrap();
        assert_eq!(believed.paths, ["src/last.rs"]);
        assert_eq!(believed.span, span('c', 1));
        let beneath = merged[1].change.as_ref().unwrap();
        assert_eq!(beneath.paths, ["src/unverified.rs"]);
        assert!(beneath.records.is_empty());
        heard.join().unwrap();
    }
}

#[test]
fn a_commit_recorded_since_its_own_parent_is_one_commit_and_asks_for_no_comparison() {
    let (h, m) = (sha('a'), sha('c'));
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&h, Some(&m)), (&m, None)])),
        ("200 OK", landed(HERE, &[(&h, None), (&m, None)])),
        (
            "200 OK",
            own(&[&recorded_since('a', 'c', 'c', "MEMBER"), &pushed('c', None)]),
        ),
        ("200 OK", commit_files(&["src/last.rs"])),
        ("200 OK", commit_files(&["src/unverified.rs"])),
    ])
    .unwrap();
    let merged = api(&url).merged(2).unwrap();
    assert_eq!(references(&merged), [h.as_str(), m.as_str()]);
    assert_eq!(merged[0].change.as_ref().unwrap().span, span('c', 1));
    assert_eq!(heard.join().unwrap().len(), 5);
}

#[test]
fn a_since_from_an_account_that_may_not_record_moves_nothing() {
    let (h, m) = (sha('a'), sha('c'));
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&h, Some(&m)), (&m, None)])),
        ("200 OK", landed(HERE, &[(&h, None), (&m, None)])),
        (
            "200 OK",
            own(&[&recorded_since('a', 'c', 'e', "NONE"), &pushed('c', None)]),
        ),
        ("200 OK", commit_files(&["src/last.rs"])),
        ("200 OK", commit_files(&["src/unverified.rs"])),
    ])
    .unwrap();
    let merged = api(&url).merged(2).unwrap();
    assert_eq!(references(&merged), [h.as_str(), m.as_str()]);
    let change = merged[0].change.as_ref().unwrap();
    assert!(change.records.is_empty());
    assert_eq!(change.rejected.len(), 2);
    assert_eq!(heard.join().unwrap().len(), 5);
}

fn record(line: &str, at: &str) -> Value {
    comment("hubot", "MEMBER", line, at)
}

#[test]
fn the_newest_verdict_at_the_commit_says_since_when_and_without_one_the_newest_checks() {
    let (h, m, b) = (sha('a'), sha('c'), sha('e'));
    let checks = |since: &str| format!("mergelint-checks sha={h} result=pass{since}");
    let verdict =
        |since: &str| format!("mergelint-verdict sha={h} verdict=PASS by=verifier{since}");
    let wide = format!(" since={b}");
    let narrow = format!(" since={m}");
    let elsewhere = format!(
        "mergelint-verdict sha={} verdict=PASS by=verifier since={b}",
        sha('7')
    );
    let submitted = format!("mergelint-submit sha={h} by=worker since={b}");
    for (records, reaches) in [
        (vec![checks(&wide), verdict(&wide)], true),
        (vec![verdict(&wide), checks(&narrow)], true),
        (vec![checks(&wide)], true),
        (vec![checks(&wide), checks(&narrow)], false),
        (vec![checks(&wide), verdict(&narrow)], false),
        (vec![checks(&wide), verdict(&wide), verdict("")], false),
        (vec![checks(&wide), verdict("")], false),
        (vec![elsewhere.clone(), submitted.clone()], false),
    ] {
        let mut head = pushed('a', Some('c'));
        head.comments = records
            .iter()
            .enumerate()
            .map(|(index, line)| record(line, &format!("0{index}")))
            .collect();
        let mut replies = vec![
            (
                "200 OK",
                line(&[(&h, Some(&m)), (&m, Some(&b)), (&b, None)]),
            ),
            ("200 OK", landed(HERE, &[(&h, None), (&m, None)])),
            ("200 OK", own(&[&head, &pushed('c', Some('e'))])),
            ("200 OK", commit_files(&["src/last.rs"])),
        ];
        if reaches {
            replies.push(("200 OK", compared(2, &b, &["src/first.rs", "src/last.rs"])));
            replies.push(("200 OK", landed(HERE, &[(&b, None)])));
            replies.push(("200 OK", own(&[&pushed('e', None)])));
        }
        replies.push(("200 OK", commit_files(&["src/beneath.rs"])));
        let (url, heard) = http(replies).unwrap();
        let merged = api(&url).merged(2).unwrap();
        let beneath = if reaches { &b } else { &m };
        assert_eq!(
            references(&merged),
            [h.as_str(), beneath.as_str()],
            "{records:?}"
        );
        let commits = if reaches { 2 } else { 1 };
        let base = if reaches { 'e' } else { 'c' };
        assert_eq!(
            merged[0].change.as_ref().unwrap().span,
            span(base, commits),
            "{records:?}"
        );
        heard.join().unwrap();
    }
}

#[test]
fn the_line_is_read_further_from_where_the_walk_passes_what_was_read() {
    let (a, b) = (sha('a'), sha('b'));
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, Some(&b))])),
        ("200 OK", line(&[(&b, None)])),
        (
            "200 OK",
            landed(
                HERE,
                &[
                    (&a, Some(pull(14).merged_into(HERE))),
                    (&b, Some(pull(13).merged_into(HERE))),
                ],
            ),
        ),
    ])
    .unwrap();
    assert_eq!(references(&api(&url).merged(5).unwrap()), ["#14", "#13"]);
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[1])["variables"]["from"], b);
}

#[test]
fn a_repository_with_no_commits_has_landed_nothing() {
    let (url, heard) = http(vec![("200 OK", no_line())]).unwrap();
    assert_eq!(api(&url).merged(5).unwrap(), []);
    assert_eq!(heard.join().unwrap().len(), 1);
}

#[test]
fn a_pull_request_of_another_repository_is_not_how_a_commit_landed_here() {
    let a = sha('a');
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, None)])),
        (
            "200 OK",
            landed(
                HERE,
                &[(&a, Some(pull(14).merged_into("upstream/widgets")))],
            ),
        ),
        ("200 OK", own(&[&pushed('a', None)])),
        ("200 OK", commit_files(&["src/list.rs"])),
    ])
    .unwrap();
    assert_eq!(references(&api(&url).merged(5).unwrap()), [a.as_str()]);
    heard.join().unwrap();
}

#[test]
fn a_repository_reached_under_a_former_name_still_finds_its_pull_requests() {
    let a = sha('a');
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, None)])),
        (
            "200 OK",
            landed(
                "acme/gadgets",
                &[(&a, Some(pull(14).merged_into("acme/gadgets")))],
            ),
        ),
    ])
    .unwrap();
    assert_eq!(references(&api(&url).merged(5).unwrap()), ["#14"]);
    heard.join().unwrap();
}

#[test]
fn a_pull_request_with_more_comments_than_one_page_is_read_whole_on_its_own() {
    let a = sha('a');
    let mut long = pull(11);
    long.comments = vec![comment("octo", "OWNER", "Ready.", "01")];
    long.more_comments = Some("c1".to_owned());
    let mut rest = pull(11);
    rest.comments = vec![comment(
        "hubot",
        "MEMBER",
        &format!("mergelint-verdict sha={} verdict=PASS", sha('f')),
        "02",
    )];
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, None)])),
        (
            "200 OK",
            landed(HERE, &[(&a, Some(long.merged_into(HERE)))]),
        ),
        ("200 OK", long.reply()),
        ("200 OK", rest.reply()),
    ])
    .unwrap();
    let merged = api(&url).merged(1).unwrap();
    assert_eq!(references(&merged), ["#11"]);
    assert_eq!(merged[0].change.as_ref().unwrap().records.len(), 1);
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[2])["variables"]["number"], 11);
    assert_eq!(sent(&heard[3])["variables"]["comments"], "c1");
}

#[test]
fn a_range_too_wide_to_list_is_not_judged_and_is_still_stepped_over() {
    let (h, m, b) = (sha('a'), sha('c'), sha('e'));
    let many: Vec<String> = (0..300)
        .map(|index| format!("src/file{index}.rs"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let (url, heard) = http(vec![
        (
            "200 OK",
            line(&[(&h, Some(&m)), (&m, Some(&b)), (&b, None)]),
        ),
        ("200 OK", landed(HERE, &[(&h, None), (&m, None)])),
        (
            "200 OK",
            own(&[
                &recorded_since('a', 'c', 'e', "MEMBER"),
                &pushed('c', Some('e')),
            ]),
        ),
        ("200 OK", commit_files(&["src/last.rs"])),
        ("200 OK", compared(2, &b, &many)),
        (
            "200 OK",
            landed(HERE, &[(&b, Some(pull(5).merged_into(HERE)))]),
        ),
    ])
    .unwrap();
    let merged = api(&url).merged(2).unwrap();
    assert_eq!(references(&merged), [h.as_str(), "#5"]);
    assert_eq!(
        merged[0].change.as_ref().unwrap_err().0,
        format!(
            "the 2 commits up to {h} change 300 files or more, which is as many as GitHub lists between two commits; open a pull request to have all of them judged"
        )
    );
    heard.join().unwrap();
}

#[test]
fn a_comparison_that_fails_stops_the_audit_and_guesses_at_nothing() {
    let (h, m) = (sha('a'), sha('c'));
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&h, Some(&m)), (&m, None)])),
        ("200 OK", landed(HERE, &[(&h, None), (&m, None)])),
        (
            "200 OK",
            own(&[&recorded_since('a', 'c', 'e', "MEMBER"), &pushed('c', None)]),
        ),
        ("200 OK", commit_files(&["src/last.rs"])),
        (
            "502 Bad Gateway",
            json!({ "message": "Server Error" }).to_string(),
        ),
    ])
    .unwrap();
    let error = api(&url).merged(2).unwrap_err().0;
    assert_eq!(
        error,
        "GitHub did not accept the request: Server Error (HTTP 502)"
    );
    heard.join().unwrap();
}

#[test]
fn an_answer_about_another_commit_than_the_one_asked_is_refused() {
    let (a, b) = (sha('a'), sha('b'));
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, None)])),
        ("200 OK", landed(HERE, &[(&b, None)])),
    ])
    .unwrap();
    assert_eq!(
        api(&url).merged(1).unwrap_err().0,
        format!(
            "GitHub's answer about the commit {a} is not in a shape mergelint knows; the default branch cannot be audited"
        )
    );
    heard.join().unwrap();
}

#[test]
fn a_pull_request_that_did_not_land_a_commit_is_not_shown_for_it_and_hides_no_commit() {
    let (a, b) = (sha('a'), sha('b'));
    let mut carried_elsewhere = pull(31).merged_into(HERE);
    carried_elsewhere["baseRefName"] = json!("next-release");
    carried_elsewhere["mergeCommit"] = json!({ "oid": sha('7') });
    let mut never_merged = pull(32).merged_into(HERE);
    never_merged["merged"] = json!(false);
    for held_by in [carried_elsewhere, never_merged] {
        let (url, heard) = http(vec![
            ("200 OK", line(&[(&a, Some(&b)), (&b, None)])),
            (
                "200 OK",
                landed(
                    HERE,
                    &[(&a, Some(held_by.clone())), (&b, Some(held_by.clone()))],
                ),
            ),
            (
                "200 OK",
                own(&[&pushed('a', Some('b')), &pushed('b', None)]),
            ),
            ("200 OK", commit_files(&["CHANGELOG.md"])),
            ("200 OK", commit_files(&["CHANGELOG.md"])),
        ])
        .unwrap();
        assert_eq!(
            references(&api(&url).merged(5).unwrap()),
            [a.as_str(), b.as_str()],
            "{held_by}"
        );
        heard.join().unwrap();
    }
}

#[test]
fn no_more_than_ten_commits_are_looked_at_in_one_question() {
    let shas: Vec<String> = "0123456789ab".chars().map(sha).collect();
    let chain: Vec<(&str, Option<&str>)> = shas
        .iter()
        .enumerate()
        .map(|(index, sha)| (sha.as_str(), shas.get(index + 1).map(String::as_str)))
        .collect();
    let brought: Vec<(&str, Option<Value>)> = shas
        .iter()
        .enumerate()
        .map(|(index, sha)| {
            (
                sha.as_str(),
                Some(pull(40 - index as u64).merged_into(HERE)),
            )
        })
        .collect();
    let (url, heard) = http(vec![
        ("200 OK", line(&chain)),
        ("200 OK", landed(HERE, &brought[..10])),
        ("200 OK", landed(HERE, &brought[10..])),
    ])
    .unwrap();
    assert_eq!(api(&url).merged(12).unwrap().len(), 12);
    let heard = heard.join().unwrap();
    let (first, second) = (asked(&heard[1]), asked(&heard[2]));
    assert!(first.contains("c9: object(oid:"), "{first}");
    assert!(!first.contains("c10: object(oid:"), "{first}");
    assert!(second.contains("c1: object(oid:"), "{second}");
    assert!(!second.contains("c2: object(oid:"), "{second}");
}

#[test]
fn a_pull_request_merged_elsewhere_is_shown_for_its_own_merge_commit_once_that_is_here() {
    let (a, b) = (sha('a'), sha('b'));
    let mut promoted = pull(31).merged_into(HERE);
    promoted["baseRefName"] = json!("next-release");
    promoted["mergeCommit"] = json!({ "oid": a });
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, Some(&b)), (&b, None)])),
        (
            "200 OK",
            landed(
                HERE,
                &[(&a, Some(promoted.clone())), (&b, Some(promoted.clone()))],
            ),
        ),
        ("200 OK", own(&[&pushed('b', None)])),
        ("200 OK", commit_files(&["CHANGELOG.md"])),
    ])
    .unwrap();
    assert_eq!(
        references(&api(&url).merged(5).unwrap()),
        ["#31", b.as_str()]
    );
    heard.join().unwrap();
}

#[test]
fn a_landed_pull_request_with_more_ci_checks_than_one_page_is_judged_from_all_of_them() {
    let a = sha('a');
    let mut crowded = pull(14);
    crowded.checks = vec![check_run("lint", "COMPLETED", "SUCCESS")];
    crowded.more_checks = Some("k1".to_owned());
    let rest = [check_run("test", "COMPLETED", "FAILURE")];
    let (url, heard) = http(vec![
        ("200 OK", line(&[(&a, None)])),
        (
            "200 OK",
            landed(HERE, &[(&a, Some(crowded.merged_into(HERE)))]),
        ),
        ("200 OK", rest_of_head(None, Some((&rest, None)))),
    ])
    .unwrap();
    let merged = api(&url).merged(1).unwrap();
    assert_eq!(merged[0].change.as_ref().unwrap().ci.len(), 2);
    let heard = heard.join().unwrap();
    assert_eq!(sent(&heard[2])["variables"]["sha"], sha('f'));
}

#[test]
fn a_landed_commit_whose_ci_errs_counts_as_failed_and_one_still_running_as_pending() {
    let (a, b) = (sha('a'), sha('b'));
    let mut reply: Value = serde_json::from_str(&landed(
        HERE,
        &[
            (&a, Some(pull(14).merged_into(HERE))),
            (&b, Some(pull(13).merged_into(HERE))),
        ],
    ))
    .unwrap();
    reply["data"]["repository"]["c0"]["statusCheckRollup"] = json!({ "state": "ERROR" });
    reply["data"]["repository"]["c1"]["statusCheckRollup"] = json!({ "state": "PENDING" });
    let (url, _) = http(vec![
        ("200 OK", line(&[(&a, Some(&b)), (&b, None)])),
        ("200 OK", reply.to_string()),
    ])
    .unwrap();
    let merged = api(&url).merged(2).unwrap();
    assert_eq!(
        merged
            .iter()
            .map(|merged| merged.landed_ci)
            .collect::<Vec<_>>(),
        [Some(Outcome::Failed), Some(Outcome::Pending)]
    );
}
