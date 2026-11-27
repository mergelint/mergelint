use mergelint_engine::{Registry, evaluate};
use mergelint_model::{
    Actor, Answers, Change, CiCheck, Level, Options, Outcome, Record, RecordKind, RuleId, Severity,
    Sha, Verdict,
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
        since: None,
    }
}

fn checks(passed: bool, at: &str) -> Record {
    Record {
        kind: RecordKind::Checks { passed },
        sha: sha(at),
        by: Actor::Agent("worker".to_owned()),
        account: Actor::Person("octo".to_owned()),
        comment: None,
        since: None,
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
        since: None,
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
