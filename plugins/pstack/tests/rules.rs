use mergelint_engine::{Registry, Ruleset, evaluate};
use mergelint_model::{
    Actor, Answer, Answers, Change, Level, Likelihood, Options, Record, RecordKind, RuleId, Scope,
    Setting, Severity, Sha, Verdict,
};

fn sha(letter: &str) -> Sha {
    Sha::parse(&letter.repeat(40)).unwrap()
}

fn agent(name: &str) -> Actor {
    Actor::Agent(name.to_owned())
}

fn shared() -> Actor {
    Actor::Person("shared".to_owned())
}

fn pass(by: Actor, at: &str) -> Record {
    Record {
        kind: RecordKind::Verdict(Verdict::Pass),
        sha: sha(at),
        by,
        account: shared(),
        comment: None,
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
    }
}

fn submitted(by: Actor) -> Record {
    Record {
        kind: RecordKind::Submitted,
        sha: sha("b"),
        by,
        account: shared(),
        comment: None,
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
    }
}

fn change(body: &str, records: Vec<Record>) -> Change {
    Change {
        head: sha("b"),
        author: agent("worker"),
        title: "fix(list): stop the flicker".to_owned(),
        body: body.to_owned(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records,
        rejected: Vec::new(),
        lines: None,
    }
}

fn registry() -> Registry {
    Registry::with([
        mergelint_plugin_mergelint::plugin(),
        mergelint_plugin_pstack::plugin(),
    ])
    .unwrap()
}

fn only(rule: &str, options: &[(&str, i64)]) -> Ruleset {
    let level = Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options: options
            .iter()
            .map(|(name, number)| ((*name).to_owned(), Setting::Number(*number)))
            .collect::<Options>(),
    };
    registry().ruleset(&[], &[level]).unwrap()
}

fn found(ruleset: &Ruleset, change: &Change) -> Vec<String> {
    evaluate(change, ruleset, &Answers::new())
        .findings
        .into_iter()
        .map(|finding| finding.message)
        .collect()
}

#[test]
fn a_verdict_from_someone_else_is_fine() {
    let rule = only("pstack/author-not-verifier", &[]);
    assert!(found(&rule, &change("", vec![pass(agent("verifier"), "b")])).is_empty());
    let a_person_of_the_agents_name = Record {
        account: Actor::Person("worker".to_owned()),
        ..pass(Actor::Person("worker".to_owned()), "b")
    };
    let records = vec![submitted(agent("worker")), a_person_of_the_agents_name];
    assert!(found(&rule, &change("", records)).is_empty());
}

#[test]
fn a_verdict_that_names_the_author_is_the_authors_whoever_wrote_the_comment() {
    let rule = only("pstack/author-not-verifier", &[]);
    let opened_by = |login: &str, records: Vec<Record>| Change {
        author: Actor::Person(login.to_owned()),
        ..change("", records)
    };
    let naming = |name: &str, account: &str, at: &str| Record {
        account: Actor::Person(account.to_owned()),
        ..pass(agent(name), at)
    };
    let own = ["the change's author recorded a verdict on its own head"];
    assert_eq!(
        found(&rule, &opened_by("octo", vec![naming("octo", "octo", "b")])),
        own
    );
    assert_eq!(
        found(
            &rule,
            &opened_by("octo", vec![naming("octo", "hubot", "b")])
        ),
        own
    );
    assert!(
        found(
            &rule,
            &opened_by("octo", vec![naming("verifier", "octo", "b")])
        )
        .is_empty()
    );
    for spelled in ["Octo", "OCTO"] {
        assert_eq!(
            found(
                &rule,
                &opened_by("octo", vec![naming(spelled, "hubot", "b")])
            ),
            own,
            "{spelled}"
        );
    }
    let shared_account_in_other_letters = vec![
        Record {
            account: Actor::Person("Shared".to_owned()),
            ..submitted(agent("worker"))
        },
        pass(Actor::Person("shared".to_owned()), "b"),
    ];
    assert_eq!(
        found(&rule, &change("", shared_account_in_other_letters)),
        [
            "a verdict on the head comes from Shared, the account the author uses, and does not say who it is by"
        ]
    );
    assert_eq!(
        found(&rule, &change("", vec![pass(agent("Worker"), "b")])),
        own
    );
    let mut on_top = naming("verifier", "hubot", "b");
    on_top.scope.after = Some(sha("a"));
    assert_eq!(
        found(
            &rule,
            &opened_by("octo", vec![naming("octo", "octo", "a"), on_top])
        ),
        [format!(
            "the verdict on the head builds on one at {} that the change's author recorded",
            sha("a")
        )]
    );
}

#[test]
fn the_authors_own_verdict_on_head_is_found() {
    let rule = only("pstack/author-not-verifier", &[]);
    assert_eq!(
        found(&rule, &change("", vec![pass(agent("worker"), "b")])).len(),
        1
    );
}

#[test]
fn a_verdict_from_the_authors_account_that_names_nobody_is_not_independent() {
    let rule = only("pstack/author-not-verifier", &[]);
    let unnamed = vec![submitted(agent("worker")), pass(shared(), "b")];
    assert_eq!(
        found(&rule, &change("", unnamed)),
        [
            "a verdict on the head comes from shared, the account the author uses, and does not say who it is by"
        ]
    );
    let named = vec![submitted(agent("worker")), pass(agent("verifier"), "b")];
    assert!(found(&rule, &change("", named)).is_empty());
    let mut elsewhere = pass(Actor::Person("hubot".to_owned()), "b");
    elsewhere.account = Actor::Person("hubot".to_owned());
    assert!(
        found(
            &rule,
            &change("", vec![submitted(agent("worker")), elsewhere])
        )
        .is_empty()
    );
    let older = vec![submitted(agent("worker")), pass(shared(), "a")];
    assert!(found(&rule, &change("", older)).is_empty());
}

#[test]
fn with_nobody_submitted_the_account_that_opened_the_change_is_the_authors() {
    let rule = only("pstack/author-not-verifier", &[]);
    let from = |login: &str, by: Actor, at: &str| Record {
        account: Actor::Person(login.to_owned()),
        ..pass(by, at)
    };
    let unnamed = |login: &str, at: &str| from(login, Actor::Person(login.to_owned()), at);
    assert_eq!(
        found(&rule, &change("", vec![unnamed("worker", "b")])),
        [
            "a verdict on the head comes from worker, the account the author uses, and does not say who it is by"
        ]
    );
    assert!(found(&rule, &change("", vec![unnamed("hubot", "b")])).is_empty());
    let named = from("worker", agent("verifier"), "b");
    assert!(found(&rule, &change("", vec![named])).is_empty());
    let mut on_top = from("hubot", agent("verifier"), "b");
    on_top.scope.after = Some(sha("a"));
    assert_eq!(
        found(&rule, &change("", vec![unnamed("worker", "a"), on_top])),
        [format!(
            "the verdict on the head builds on one at {} that comes from the account the author uses and does not say who it is by",
            sha("a")
        )]
    );
}

#[test]
fn a_verdict_the_heads_verdict_builds_on_is_not_the_authors_either() {
    let rule = only("pstack/author-not-verifier", &[]);
    let after = |mut verdict: Record, earlier: &str| {
        verdict.scope.after = Some(sha(earlier));
        verdict
    };
    let whole = "someone who did not write the change verifies the whole of it, then records it with `mergelint verdict <change> <verdict> --by <name> --whole`";
    let on_the_authors = change(
        "",
        vec![
            pass(agent("worker"), "a"),
            after(pass(agent("verifier"), "b"), "a"),
        ],
    );
    let report = evaluate(&on_the_authors, &rule, &Answers::new());
    assert_eq!(
        report
            .findings
            .iter()
            .map(|finding| (finding.message.as_str(), finding.action.as_str()))
            .collect::<Vec<_>>(),
        [(
            format!(
                "the verdict on the head builds on one at {} that the change's author recorded",
                sha("a")
            )
            .as_str(),
            whole
        )]
    );
    let two_below = vec![
        pass(agent("worker"), "a"),
        after(pass(agent("other"), "c"), "a"),
        after(pass(agent("verifier"), "b"), "c"),
    ];
    assert_eq!(found(&rule, &change("", two_below)).len(), 1);
    let unnamed = vec![
        submitted(agent("worker")),
        pass(shared(), "a"),
        after(pass(agent("verifier"), "b"), "a"),
    ];
    assert_eq!(
        found(&rule, &change("", unnamed)),
        [format!(
            "the verdict on the head builds on one at {} that comes from the account the author uses and does not say who it is by",
            sha("a")
        )]
    );
    let on_someone_elses = vec![
        pass(agent("worker"), "c"),
        pass(agent("other"), "a"),
        after(pass(agent("verifier"), "b"), "a"),
    ];
    assert!(found(&rule, &change("", on_someone_elses)).is_empty());
    let the_whole = vec![pass(agent("worker"), "a"), pass(agent("verifier"), "b")];
    assert!(found(&rule, &change("", the_whole)).is_empty());
}

#[test]
fn the_authors_checks_and_older_verdicts_are_not_verdicts_on_head() {
    let rule = only("pstack/author-not-verifier", &[]);
    let checks = Record {
        kind: RecordKind::Checks { passed: true },
        sha: sha("b"),
        by: agent("worker"),
        account: shared(),
        comment: None,
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
    };
    let records = vec![checks, pass(agent("worker"), "a")];
    assert!(found(&rule, &change("", records)).is_empty());
}

#[test]
fn a_description_in_pstacks_shape_is_fine_with_headings_left_out() {
    let rule = only("pstack/pr-body-format", &[]);
    let full = "## Why\nIt flickered.\n\n## What changed\nOne render.\n\n## Scope\nThe list.\n\n## Tradeoffs\nNone.\n\n## Blast Radius\nSmall.\n\n## Verification\nWatched it.\n";
    assert!(found(&rule, &change(full, Vec::new())).is_empty());
    let short = "## Why\nIt flickered.\n\n## Verification\nWatched it.\n";
    assert!(found(&rule, &change(short, Vec::new())).is_empty());
}

#[test]
fn a_heading_after_code_in_a_list_item_is_still_checked() {
    let rule = only("pstack/pr-body-format", &[]);
    let listed = "## Verification\n- ```sh\n  cargo test\n  ```\n## Why\n";
    assert_eq!(
        found(&rule, &change(listed, Vec::new())),
        [
            "the heading Why is out of order; the order is Why, What changed, Scope, Tradeoffs, Blast Radius, Verification"
        ]
    );
}

#[test]
fn a_heading_out_of_order_or_of_another_name_is_found() {
    let rule = only("pstack/pr-body-format", &[]);
    let swapped = "## Verification\nWatched it.\n\n## Why\nIt flickered.\n";
    assert_eq!(
        found(&rule, &change(swapped, Vec::new())),
        [
            "the heading Why is out of order; the order is Why, What changed, Scope, Tradeoffs, Blast Radius, Verification"
        ]
    );
    let other = "## Why\nIt flickered.\n\n## Summary\nOne render.\n";
    assert_eq!(
        found(&rule, &change(other, Vec::new())),
        [
            "the heading Summary is not one of Why, What changed, Scope, Tradeoffs, Blast Radius, Verification"
        ]
    );
}

#[test]
fn the_line_limit_is_40_until_the_repository_sets_its_own() {
    let long = "line\n".repeat(41);
    let default = only("pstack/pr-body-format", &[]);
    assert_eq!(
        found(&default, &change(&long, Vec::new())),
        ["the description has 41 lines; the limit is 40"]
    );
    assert!(found(&default, &change(&"line\n".repeat(40), Vec::new())).is_empty());
    let loosened = only("pstack/pr-body-format", &[("max_lines", 60)]);
    assert!(found(&loosened, &change(&long, Vec::new())).is_empty());
}

#[test]
fn the_question_about_the_reason_is_asked_of_the_title_and_the_body() {
    let rule = only("pstack/description-says-why", &[]);
    let described = change("## Why\nIt flickered.\n", Vec::new());
    let questions = rule.questions(&described);
    assert_eq!(
        questions[0].state,
        "fix(list): stop the flicker\n\n## Why\nIt flickered.\n"
    );
    let unlikely: Answers = [(
        RuleId::parse("pstack/description-says-why").unwrap(),
        Ok(Answer::Likelihood(
            Likelihood::from_probability(0.02).unwrap(),
        )),
    )]
    .into_iter()
    .collect();
    assert!(evaluate(&described, &rule, &unlikely).blocked());
}

#[test]
fn the_recommended_preset_needs_checks_and_a_verdict_from_someone_else_and_asks_nothing() {
    let ruleset = registry()
        .ruleset(&["pstack/recommended".to_owned()], &[])
        .unwrap();
    assert!(ruleset.questions(&change("", Vec::new())).is_empty());
    let blocked = |records| evaluate(&change("", records), &ruleset, &Answers::new()).blocked();
    let checks = || Record {
        kind: RecordKind::Checks { passed: true },
        sha: sha("b"),
        by: agent("worker"),
        account: shared(),
        comment: None,
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
    };
    assert!(blocked(vec![checks(), pass(agent("worker"), "b")]));
    assert!(blocked(vec![pass(agent("verifier"), "b")]));
    assert!(blocked(Vec::new()));
    assert!(!blocked(vec![checks(), pass(agent("verifier"), "b")]));
}
