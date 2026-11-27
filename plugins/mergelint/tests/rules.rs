use mergelint_engine::{Registry, evaluate};
use mergelint_model::{
    Actor, Answers, Change, CiCheck, Depth, Level, Options, Outcome, Record, RecordKind, RuleId,
    Scope, Severity, Sha, Verdict,
};

fn sha(letter: &str) -> Sha {
    Sha::parse(&letter.repeat(40)).unwrap()
}

fn verdict(verdict: Verdict, at: &str) -> Record {
    Record {
        kind: RecordKind::Verdict(verdict),
        sha: sha(at),
        by: Actor::Agent("verifier".to_owned()),
        account: Actor::Person("octo".to_owned()),
        comment: None,
        scope: Scope::default(),
    }
}

fn checks(passed: bool, at: &str) -> Record {
    Record {
        kind: RecordKind::Checks { passed },
        sha: sha(at),
        by: Actor::Agent("worker".to_owned()),
        account: Actor::Person("octo".to_owned()),
        comment: None,
        scope: Scope::default(),
    }
}

fn messages(records: Vec<Record>) -> Vec<String> {
    found("mergelint/verdict-covers-head", records)
}

fn found(rule: &str, records: Vec<Record>) -> Vec<String> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry.ruleset(&[], &[only]).unwrap();
    let change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        records,
        rejected: Vec::new(),
    };
    let report = evaluate(&change, &ruleset, &Answers::new());
    report
        .findings
        .into_iter()
        .map(|finding| finding.message)
        .collect()
}

#[test]
fn a_passing_verdict_at_head_is_enough() {
    assert!(messages(vec![verdict(Verdict::Pass, "b")]).is_empty());
    assert!(messages(vec![verdict(Verdict::PassWithNotes, "b")]).is_empty());
}

#[test]
fn a_verdict_at_an_earlier_commit_does_not_cover_head() {
    let found = messages(vec![verdict(Verdict::Pass, "a")]);
    assert_eq!(
        found,
        [format!(
            "no verdict was recorded at head {}",
            "b".repeat(40)
        )]
    );
}

#[test]
fn the_newest_verdict_at_head_decides() {
    let failed_last = messages(vec![
        verdict(Verdict::Pass, "b"),
        verdict(Verdict::Fail, "b"),
    ]);
    assert_eq!(
        failed_last,
        [format!(
            "the newest verdict at head {} is FAIL",
            "b".repeat(40)
        )]
    );
    assert!(
        messages(vec![
            verdict(Verdict::Fail, "b"),
            verdict(Verdict::Pass, "b")
        ])
        .is_empty()
    );
}

#[test]
fn a_verdict_that_could_not_run_never_passes() {
    for unable in [Verdict::CannotRun, Verdict::NotRun] {
        assert_eq!(messages(vec![verdict(unable, "b")]).len(), 1);
    }
}

#[test]
fn records_that_are_not_verdicts_do_not_count() {
    let checks = Record {
        kind: RecordKind::Checks { passed: true },
        sha: sha("b"),
        by: Actor::Agent("worker".to_owned()),
        account: Actor::Person("octo".to_owned()),
        comment: None,
        scope: Scope::default(),
    };
    assert_eq!(messages(vec![checks]).len(), 1);
}

#[test]
fn a_record_that_could_not_be_read_is_reported_as_a_warning() {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let ruleset = registry
        .ruleset(&["mergelint/recommended".to_owned()], &[])
        .unwrap();
    let change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        records: vec![checks(true, "b"), verdict(Verdict::Pass, "b")],
        rejected: vec![
            "sha is missing in the record \"mergelint-verdict verdict=PASS\"".to_owned(),
        ],
    };
    let report = evaluate(&change, &ruleset, &Answers::new());
    assert_eq!(report.findings.len(), 1);
    assert_eq!(
        report.findings[0].rule.to_string(),
        "mergelint/records-hold-together"
    );
    assert!(!report.blocked());
}

#[test]
fn checks_that_passed_at_head_are_enough() {
    assert!(found("mergelint/checks-pass-at-head", vec![checks(true, "b")]).is_empty());
}

#[test]
fn checks_at_an_earlier_commit_or_none_at_all_are_not_checks_at_head() {
    let missing = [format!(
        "no checks were recorded at head {}",
        "b".repeat(40)
    )];
    assert_eq!(
        found("mergelint/checks-pass-at-head", vec![checks(true, "a")]),
        missing
    );
    assert_eq!(found("mergelint/checks-pass-at-head", Vec::new()), missing);
    let only_a_verdict = vec![verdict(Verdict::Pass, "b")];
    assert_eq!(
        found("mergelint/checks-pass-at-head", only_a_verdict),
        missing
    );
}

#[test]
fn the_newest_checks_at_head_decide() {
    let failed_last = vec![checks(true, "b"), checks(false, "b")];
    assert_eq!(
        found("mergelint/checks-pass-at-head", failed_last),
        [format!(
            "the newest checks at head {} failed",
            "b".repeat(40)
        )]
    );
    let passed_last = vec![checks(false, "b"), checks(true, "b")];
    assert!(found("mergelint/checks-pass-at-head", passed_last).is_empty());
}

#[test]
fn the_recommended_preset_needs_both_checks_and_a_verdict_at_head() {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let ruleset = registry
        .ruleset(&["mergelint/recommended".to_owned()], &[])
        .unwrap();
    let blocked = |records| {
        let change = Change {
            head: sha("b"),
            author: Actor::Agent("worker".to_owned()),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            records,
            rejected: Vec::new(),
        };
        evaluate(&change, &ruleset, &Answers::new()).blocked()
    };
    assert!(blocked(vec![verdict(Verdict::Pass, "b")]));
    assert!(blocked(vec![checks(true, "b")]));
    assert!(blocked(vec![
        checks(false, "b"),
        verdict(Verdict::Pass, "b")
    ]));
    assert!(!blocked(vec![
        checks(true, "b"),
        verdict(Verdict::Pass, "b")
    ]));
}

fn ci(checks: &[(&str, Outcome)]) -> Vec<String> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse("mergelint/ci-passes").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry.ruleset(&[], &[only]).unwrap();
    let change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: Vec::new(),
        ci: checks
            .iter()
            .map(|(name, outcome)| CiCheck {
                name: (*name).to_owned(),
                outcome: *outcome,
            })
            .collect(),
        span: None,
        records: Vec::new(),
        rejected: Vec::new(),
    };
    evaluate(&change, &ruleset, &Answers::new())
        .findings
        .into_iter()
        .map(|finding| finding.message)
        .collect()
}

#[test]
fn ci_passes_when_every_check_the_forge_reports_passed() {
    assert!(ci(&[("build", Outcome::Passed), ("test", Outcome::Passed)]).is_empty());
}

#[test]
fn a_failed_or_unfinished_ci_check_is_found_by_name() {
    let checks = [
        ("build", Outcome::Passed),
        ("test", Outcome::Failed),
        ("lint", Outcome::Pending),
    ];
    assert_eq!(
        ci(&checks),
        [
            "the CI check \"test\" failed",
            "the CI check \"lint\" has not finished"
        ]
    );
}

#[test]
fn a_head_with_no_ci_checks_has_not_passed_ci() {
    assert_eq!(
        ci(&[]),
        [format!(
            "the forge reports no CI checks for head {}",
            "b".repeat(40)
        )]
    );
}

#[test]
fn the_recommended_preset_does_not_require_ci() {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let ruleset = registry
        .ruleset(&["mergelint/recommended".to_owned()], &[])
        .unwrap();
    assert!(
        ruleset
            .rules()
            .all(|(rule, _)| rule.id.name() != "ci-passes")
    );
}

fn depths() -> Vec<Depth> {
    vec![
        Depth {
            name: "none".to_owned(),
            only: vec!["**/*.lock".to_owned()],
            ask: None,
        },
        Depth {
            name: "light".to_owned(),
            only: vec!["docs/**".to_owned(), "**/*.md".to_owned()],
            ask: Some("Read the diff.".to_owned()),
        },
        Depth {
            name: "full".to_owned(),
            only: Vec::new(),
            ask: None,
        },
    ]
}

fn verdict_at(verdict: Verdict, depth: Option<&str>) -> Record {
    Record {
        scope: Scope {
            since: None,
            depth: depth.map(str::to_owned),
        },
        ..self::verdict(verdict, "b")
    }
}

fn asked(depths: Vec<Depth>, paths: &[&str], records: Vec<Record>) -> Vec<(String, String)> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse("mergelint/verdict-covers-head").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry.ruleset(&[], &[only]).unwrap().verified_at(depths);
    let change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        ci: Vec::new(),
        span: None,
        records,
        rejected: Vec::new(),
    };
    evaluate(&change, &ruleset, &Answers::new())
        .findings
        .into_iter()
        .map(|finding| (finding.message, finding.action))
        .collect()
}

const DOCS: [&str; 2] = ["docs/commands.md", "README.md"];
const CODE: [&str; 2] = ["docs/commands.md", "src/lib.rs"];
const LOCK: [&str; 1] = ["Cargo.lock"];

#[test]
fn a_verifier_is_told_the_depth_the_change_is_asked_for_and_what_that_means() {
    let head = "b".repeat(40);
    assert_eq!(
        asked(depths(), &DOCS, Vec::new()),
        [(
            format!("no verdict was recorded at head {head}"),
            "verify the head at the depth `light` (Read the diff.), then record it with `mergelint verdict <change> <verdict> --by <your name>`".to_owned()
        )]
    );
    assert_eq!(
        asked(depths(), &CODE, vec![verdict_at(Verdict::NotRun, None)]),
        [(
            format!("the newest verdict at head {head} is not-run"),
            "verify the head where it can be run at the depth `full`, then record it with `mergelint verdict <change> <verdict> --by <your name>`".to_owned()
        )]
    );
    assert_eq!(
        asked(Vec::new(), &CODE, Vec::new()),
        [(
            format!("no verdict was recorded at head {head}"),
            "verify the head, then record it with `mergelint verdict <change> <verdict> --by <your name>`".to_owned()
        )]
    );
}

#[test]
fn a_verdict_covers_the_depth_it_was_given_at_and_the_lighter_ones() {
    for (paths, recorded) in [
        (&DOCS[..], Some("light")),
        (&DOCS[..], Some("full")),
        (&DOCS[..], None),
        (&CODE[..], Some("full")),
        (&CODE[..], None),
        (&LOCK[..], Some("none")),
        (&LOCK[..], Some("light")),
    ] {
        assert_eq!(
            asked(depths(), paths, vec![verdict_at(Verdict::Pass, recorded)]),
            [],
            "{paths:?} at {recorded:?}"
        );
    }
}

#[test]
fn a_verdict_given_at_a_lighter_depth_than_the_change_asks_for_does_not_cover_it() {
    let head = "b".repeat(40);
    for recorded in ["light", "none", "gone"] {
        assert_eq!(
            asked(
                depths(),
                &CODE,
                vec![verdict_at(Verdict::Pass, Some(recorded))]
            ),
            [(
                format!(
                    "the newest verdict at head {head} was given at the depth `{recorded}`, which does not cover what this change asks for"
                ),
                "verify the head at the depth `full`, then record it with `mergelint verdict <change> <verdict> --by <your name>`".to_owned()
            )]
        );
    }
}

#[test]
fn a_change_at_the_depth_none_needs_no_verdict_and_is_still_stopped_by_a_failing_one() {
    assert_eq!(asked(depths(), &LOCK, Vec::new()), []);
    assert_eq!(
        asked(depths(), &LOCK, vec![verdict_at(Verdict::NotRun, None)]),
        []
    );
    assert_eq!(
        asked(
            depths(),
            &LOCK,
            vec![verdict_at(Verdict::Fail, Some("none"))]
        )
        .len(),
        1
    );
}

#[test]
fn a_change_no_depth_takes_is_asked_for_everything() {
    let narrow = vec![depths().remove(1)];
    assert_eq!(asked(narrow.clone(), &CODE, Vec::new()).len(), 1);
    assert_eq!(
        asked(
            narrow.clone(),
            &CODE,
            vec![verdict_at(Verdict::Pass, Some("light"))]
        )
        .len(),
        1
    );
    assert_eq!(
        asked(narrow.clone(), &CODE, vec![verdict_at(Verdict::Pass, None)]),
        []
    );
    assert_eq!(
        asked(narrow, &[], vec![verdict_at(Verdict::Pass, Some("light"))]).len(),
        1
    );
}

#[test]
fn a_verdict_that_is_owed_says_who_has_started_verifying() {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse("mergelint/verdict-covers-head").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry.ruleset(&[], &[only]).unwrap();
    let started = Record {
        kind: RecordKind::VerifyStarted { from: None },
        by: Actor::Agent("verifier-a".to_owned()),
        ..verdict(Verdict::Pass, "b")
    };
    for (records, holder) in [
        (vec![], None),
        (vec![started.clone()], Some("verifier-a")),
        (vec![started.clone(), verdict(Verdict::NotRun, "b")], None),
        (vec![started, verdict(Verdict::Fail, "b")], None),
    ] {
        let change = Change {
            head: sha("b"),
            author: Actor::Agent("worker".to_owned()),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            records,
            rejected: Vec::new(),
        };
        let findings = evaluate(&change, &ruleset, &Answers::new()).findings;
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0]
                .held_by
                .as_ref()
                .map(Actor::to_string)
                .as_deref(),
            holder
        );
    }
}
