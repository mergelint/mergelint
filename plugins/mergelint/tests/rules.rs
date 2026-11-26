use mergelint_engine::{Registry, evaluate};
use mergelint_model::{Actor, Answers, Change, Record, RecordKind, Sha, Verdict};

fn sha(letter: &str) -> Sha {
    Sha::parse(&letter.repeat(40)).unwrap()
}

fn verdict(verdict: Verdict, at: &str) -> Record {
    Record {
        kind: RecordKind::Verdict(verdict),
        sha: sha(at),
        by: Actor::Agent("verifier".to_owned()),
    }
}

fn messages(records: Vec<Record>) -> Vec<String> {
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
            "the newest verdict at head {} is Fail",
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
        records: vec![verdict(Verdict::Pass, "b")],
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
