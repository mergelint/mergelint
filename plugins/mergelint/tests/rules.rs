use mergelint_engine::{Registry, evaluate, evaluate_since};
use mergelint_model::{
    Actor, Answers, Change, CiCheck, Delta, Depth, Level, Options, Outcome, Record, RecordKind,
    RuleId, Scope, Severity, Sha, Span, Verdict,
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
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
    }
}

fn checks(passed: bool, at: &str) -> Record {
    Record {
        kind: RecordKind::Checks { passed },
        sha: sha(at),
        by: Actor::Agent("worker".to_owned()),
        account: Actor::Person("octo".to_owned()),
        comment: None,
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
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
        proposed: Default::default(),
        loosens: Vec::new(),
        records,
        rejected: Vec::new(),
        lines: None,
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
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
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
        proposed: Default::default(),
        loosens: Vec::new(),
        records: vec![checks(true, "b"), verdict(Verdict::Pass, "b")],
        rejected: vec![
            "sha is missing in the record \"mergelint-verdict verdict=PASS\"".to_owned(),
        ],
        lines: None,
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
            proposed: Default::default(),
            loosens: Vec::new(),
            records,
            rejected: Vec::new(),
            lines: None,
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
        proposed: Default::default(),
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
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
            depth: depth.map(str::to_owned),
            ..Scope::default()
        },
        ..self::verdict(verdict, "b")
    }
}

fn asked(depths: Vec<Depth>, paths: &[&str], records: Vec<Record>) -> Vec<(String, String)> {
    asked_over(depths, paths, records, None)
}

fn asked_over(
    depths: Vec<Depth>,
    paths: &[&str],
    records: Vec<Record>,
    span: Option<Span>,
) -> Vec<(String, String)> {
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
        span,
        proposed: Default::default(),
        loosens: Vec::new(),
        records,
        rejected: Vec::new(),
        lines: None,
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
            format!(
                "verify the head at the depth `light` (Read the diff.), then record it with `mergelint verdict <change> <verdict> --by <your name> --head {head}`"
            )
        )]
    );
    assert_eq!(
        asked(depths(), &CODE, vec![verdict_at(Verdict::NotRun, None)]),
        [(
            format!("the newest verdict at head {head} is not-run"),
            format!(
                "verify the head where it can be run at the depth `full` (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head {head}`"
            )
        )]
    );
    assert_eq!(
        asked(Vec::new(), &CODE, Vec::new()),
        [(
            format!("no verdict was recorded at head {head}"),
            format!(
                "verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head {head}`"
            )
        )]
    );
}

#[test]
fn a_verifier_is_told_how_to_read_the_whole_change_when_its_base_is_known() {
    let (base, head) = ("a".repeat(40), "b".repeat(40));
    let span = Span {
        base: Some(sha("a")),
        commits: 3,
    };
    assert_eq!(
        asked_over(Vec::new(), &CODE, Vec::new(), Some(span))[0].1,
        format!(
            "verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), reading `git diff {base}...{head}` and the messages in `git log --reverse {base}..{head}`, then record it with `mergelint verdict <change> <verdict> --by <your name> --head {head}`"
        )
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
                format!(
                    "verify the head at the depth `full` (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head {head}`"
                )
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
            proposed: Default::default(),
            loosens: Vec::new(),
            records,
            rejected: Vec::new(),
            lines: None,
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

fn built(verdict: Verdict, at: &str, depth: Option<&str>, after: Option<&str>) -> Record {
    Record {
        scope: Scope {
            depth: depth.map(str::to_owned),
            after: after.map(sha),
            ..Scope::default()
        },
        ..self::verdict(verdict, at)
    }
}

fn judged(
    builds: bool,
    paths: &[&str],
    delta: Option<&Delta>,
    records: Vec<Record>,
) -> Vec<(String, String)> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse("mergelint/verdict-covers-head").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry
        .ruleset(&[], &[only])
        .unwrap()
        .verified_at(depths())
        .building_on_verdicts(builds);
    let change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records,
        rejected: Vec::new(),
        lines: None,
    };
    evaluate_since(&change, delta, &ruleset, &Answers::new())
        .findings
        .into_iter()
        .map(|finding| (finding.message, finding.action))
        .collect()
}

#[test]
fn a_verdict_about_what_changed_since_an_earlier_one_covers_the_change_together_with_it() {
    let full_then = || built(Verdict::Fail, "a", Some("full"), None);
    for (records, covered) in [
        (
            vec![
                full_then(),
                built(Verdict::Pass, "b", Some("light"), Some("a")),
            ],
            true,
        ),
        (
            vec![
                built(Verdict::PassWithNotes, "a", Some("full"), None),
                built(Verdict::Pass, "b", Some("light"), Some("a")),
            ],
            true,
        ),
        (
            vec![
                built(Verdict::Pass, "a", Some("light"), None),
                built(Verdict::Pass, "b", Some("full"), Some("a")),
            ],
            true,
        ),
        (
            vec![
                built(Verdict::Pass, "c", Some("full"), None),
                built(Verdict::Fail, "a", Some("light"), Some("c")),
                built(Verdict::Pass, "b", Some("light"), Some("a")),
            ],
            true,
        ),
        (
            vec![
                built(Verdict::Pass, "a", Some("light"), None),
                built(Verdict::Pass, "b", Some("light"), Some("a")),
            ],
            false,
        ),
        (
            vec![
                built(Verdict::NotRun, "a", Some("full"), None),
                built(Verdict::Pass, "b", Some("light"), Some("a")),
            ],
            false,
        ),
        (
            vec![built(Verdict::Pass, "b", Some("light"), Some("a"))],
            false,
        ),
        (
            vec![
                built(Verdict::Pass, "a", Some("full"), Some("c")),
                built(Verdict::Pass, "b", Some("light"), Some("a")),
            ],
            false,
        ),
        (
            vec![
                built(Verdict::Pass, "a", Some("full"), Some("b")),
                built(Verdict::Pass, "b", Some("full"), Some("a")),
            ],
            false,
        ),
    ] {
        assert_eq!(
            judged(true, &CODE, None, records.clone()).is_empty(),
            covered,
            "{records:?}"
        );
    }
}

#[test]
fn a_verdict_that_stands_on_nothing_sound_is_told_which_way_it_fails() {
    let head = "b".repeat(40);
    let on_nothing = vec![built(Verdict::Pass, "b", Some("full"), Some("a"))];
    assert_eq!(
        judged(true, &CODE, None, on_nothing)[0].0,
        format!(
            "the newest verdict at head {head} builds on a verdict at {} that is not on record, or that did not verify",
            "a".repeat(40)
        )
    );
    let round_and_round = vec![
        built(Verdict::Pass, "a", Some("full"), Some("b")),
        built(Verdict::Pass, "b", Some("full"), Some("a")),
    ];
    assert_eq!(
        judged(true, &CODE, None, round_and_round)[0].0,
        format!(
            "the newest verdict at head {head} builds on more than 10 verdicts, one on another"
        )
    );
}

#[test]
fn a_verifier_is_told_when_what_changed_since_asks_for_no_verification_of_its_own() {
    let delta = Delta {
        after: sha("a"),
        paths: LOCK.iter().map(|path| (*path).to_owned()).collect(),
        commits: 1,
    };
    let earlier = vec![built(Verdict::Pass, "a", Some("full"), None)];
    assert_eq!(
        judged(true, &CODE, Some(&delta), earlier)[0].1,
        format!(
            "read the verdict at {a} and verify what changed since it, 1 commit in files that ask for no verification of their own, reading `git diff {a}..{b}` and the messages in `git log --reverse {a}..{b}`, then record it with `mergelint verdict <change> <verdict> --by <your name> --head {b}`",
            a = "a".repeat(40),
            b = "b".repeat(40)
        )
    );
}

#[test]
fn a_verdict_about_what_changed_since_another_counts_only_where_the_repository_says_so() {
    let records = vec![
        built(Verdict::Fail, "a", Some("full"), None),
        built(Verdict::Pass, "b", Some("full"), Some("a")),
    ];
    assert!(judged(true, &CODE, None, records.clone()).is_empty());
    assert_eq!(
        judged(false, &CODE, None, records),
        [(
            format!(
                "the newest verdict at head {} is about what changed since {}, and this repository asks for the whole change to be verified",
                "b".repeat(40),
                "a".repeat(40)
            ),
            format!(
                "verify the head at the depth `full` (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head {}`",
                "b".repeat(40)
            )
        )]
    );
}

#[test]
fn a_verifier_is_told_what_changed_since_the_last_verdict_and_how_deep_that_is() {
    let delta = Delta {
        after: sha("a"),
        paths: vec!["docs/commands.md".to_owned()],
        commits: 2,
    };
    let told = |builds: bool, earlier: Verdict| {
        let earlier = vec![built(earlier, "a", Some("full"), None)];
        judged(builds, &CODE, Some(&delta), earlier)[0].1.clone()
    };
    assert_eq!(
        told(true, Verdict::Pass),
        format!(
            "read the verdict at {a} and verify what changed since it, 2 commits at the depth `light` (Read the diff.), reading `git diff {a}..{b}` and the messages in `git log --reverse {a}..{b}`, then record it with `mergelint verdict <change> <verdict> --by <your name> --head {b}`",
            a = "a".repeat(40),
            b = "b".repeat(40)
        )
    );
    assert_eq!(
        told(true, Verdict::Fail),
        format!(
            "read the FAIL at {a}, verify that what it found is put right and what changed since it, 2 commits at the depth `light` (Read the diff.), reading `git diff {a}..{b}` and the messages in `git log --reverse {a}..{b}`, then record it with `mergelint verdict <change> <verdict> --by <your name> --head {b}`",
            a = "a".repeat(40),
            b = "b".repeat(40)
        )
    );
    assert_eq!(
        told(false, Verdict::Fail),
        format!(
            "verify the head at the depth `full` (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head {}`",
            "b".repeat(40)
        )
    );
}

fn checked(records: Vec<Record>, paths: &[&str]) -> Vec<(String, String)> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse("mergelint/checks-pass-at-head").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry.ruleset(&[], &[only]).unwrap().checked_by(vec![
        ("rust".to_owned(), Vec::new()),
        ("mac-ui".to_owned(), vec!["ui/**".to_owned()]),
    ]);
    let change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records,
        rejected: Vec::new(),
        lines: None,
    };
    evaluate(&change, &ruleset, &Answers::new())
        .findings
        .into_iter()
        .map(|finding| (finding.message, finding.action))
        .collect()
}

fn one(passed: bool, name: &str) -> Record {
    Record {
        scope: Scope {
            check: Some(name.to_owned()),
            ..Scope::default()
        },
        ..checks(passed, "b")
    }
}

#[test]
fn checks_recorded_one_by_one_on_several_machines_add_up_to_what_the_change_needs() {
    let head = "b".repeat(40);
    let ui = ["ui/home.tsx"];
    assert!(checked(vec![one(true, "rust"), one(true, "mac-ui")], &ui).is_empty());
    assert!(checked(vec![one(true, "rust")], &["src/lib.rs"]).is_empty());
    assert_eq!(
        checked(vec![one(true, "rust")], &ui),
        [(
            format!("no checks were recorded at head {head} for: mac-ui"),
            "run `mergelint check <change> --only mac-ui` in a clean checkout of the head, where they can run".to_owned()
        )]
    );
    assert_eq!(
        checked(vec![one(true, "rust"), one(false, "mac-ui")], &ui),
        [(
            format!("the newest checks at head {head} failed: mac-ui"),
            "fix what they found, push, then run `mergelint check <change> --only mac-ui`"
                .to_owned()
        )]
    );
    assert!(
        checked(
            vec![one(false, "mac-ui"), one(true, "mac-ui"), one(true, "rust")],
            &ui
        )
        .is_empty()
    );
    assert!(checked(vec![one(false, "mac-ui"), checks(true, "b")], &ui).is_empty());
    assert_eq!(
        checked(vec![checks(true, "b"), one(false, "rust")], &ui),
        [(
            format!("the newest checks at head {head} failed: rust"),
            "fix what they found, push, then run `mergelint check <change> --only rust`".to_owned()
        )]
    );
    assert_eq!(
        checked(vec![checks(false, "b")], &ui)[0].0,
        format!("the newest checks at head {head} failed")
    );
}

fn proposed_found(
    rule: &str,
    options: Options,
    proposed: mergelint_model::Proposed,
) -> Vec<(String, String)> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options,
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
        proposed,
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    };
    evaluate(&change, &ruleset, &Answers::new())
        .findings
        .into_iter()
        .map(|finding| (finding.message, finding.action))
        .collect()
}

#[test]
fn a_draft_a_held_change_and_one_aimed_away_from_the_default_branch_do_not_merge() {
    use mergelint_model::{Proposed, Setting};
    let ready = Proposed {
        into: Some("main".to_owned()),
        default_branch: Some("main".to_owned()),
        labels: vec!["ui".to_owned()],
        ..Proposed::default()
    };
    assert!(proposed_found("mergelint/not-draft", Options::new(), ready.clone()).is_empty());
    assert_eq!(
        proposed_found(
            "mergelint/not-draft",
            Options::new(),
            Proposed {
                draft: true,
                ..ready.clone()
            }
        ),
        [(
            "the pull request is still a draft".to_owned(),
            "run `mergelint ready <change>` to mark it ready for review".to_owned()
        )]
    );
    let labelled = |labels: &[&str]| Proposed {
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
        ..ready.clone()
    };
    assert!(proposed_found("mergelint/not-held", Options::new(), ready.clone()).is_empty());
    assert_eq!(
        proposed_found("mergelint/not-held", Options::new(), labelled(&["hold"]))[0].0,
        "the change is labelled hold, which holds it"
    );
    assert_eq!(
        proposed_found("mergelint/not-held", Options::new(), labelled(&["HOLD"]))[0].0,
        "the change is labelled HOLD, which holds it"
    );
    let ours: Options = [(
        "labels".to_owned(),
        Setting::Text("team:hold, rebasing".to_owned()),
    )]
    .into_iter()
    .collect();
    assert!(proposed_found("mergelint/not-held", ours.clone(), labelled(&["hold"])).is_empty());
    let none: Options = [("labels".to_owned(), Setting::Text(String::new()))]
        .into_iter()
        .collect();
    assert_eq!(
        proposed_found("mergelint/not-held", none, labelled(&["hold"]))[0].0,
        "the change is labelled hold, which holds it"
    );
    assert_eq!(
        proposed_found("mergelint/not-held", ours, labelled(&["rebasing", "ui"]))[0].0,
        "the change is labelled rebasing, which holds it"
    );
    assert!(
        proposed_found(
            "mergelint/targets-default-branch",
            Options::new(),
            ready.clone()
        )
        .is_empty()
    );
    assert!(
        proposed_found(
            "mergelint/targets-default-branch",
            Options::new(),
            Proposed::default()
        )
        .is_empty()
    );
    assert_eq!(
        proposed_found(
            "mergelint/targets-default-branch",
            Options::new(),
            Proposed {
                into: Some("feature/search".to_owned()),
                ..ready
            }
        ),
        [(
            "the pull request merges into feature/search, not the default branch main".to_owned(),
            "retarget it to main, or land what it is stacked on first".to_owned()
        )]
    );
}

#[test]
fn a_failing_run_of_every_check_fails_when_no_check_is_wanted_whatever_order_its_lines_came_in() {
    let one = |name: &str, passed: bool| Record {
        scope: Scope {
            check: Some(name.to_owned()),
            ..Scope::default()
        },
        ..checks(passed, "b")
    };
    for records in [
        vec![one("build", false), one("test", true), checks(false, "b")],
        vec![checks(false, "b"), one("build", false), one("test", true)],
    ] {
        assert_eq!(
            found("mergelint/checks-pass-at-head", records.clone()),
            [format!(
                "the newest checks at head {} failed",
                "b".repeat(40)
            )],
            "{records:?}"
        );
    }
}

#[test]
fn a_loosening_lands_only_once_one_of_the_people_named_approves_it_at_its_head() {
    use mergelint_model::{Approval, Proposed, Setting};
    let judged = |people: Option<&str>, approvals: &[(&str, &str)]| {
        let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
        let mut options = Options::new();
        if let Some(people) = people {
            options.insert("people".to_owned(), Setting::Text(people.to_owned()));
        }
        let only = Level {
            rule: RuleId::parse("mergelint/rules-not-loosened").unwrap(),
            severity: Severity::Error,
            options,
        };
        let ruleset = registry.ruleset(&[], &[only]).unwrap();
        let change = Change {
            head: sha("b"),
            author: Actor::Agent("worker".to_owned()),
            title: String::new(),
            body: String::new(),
            paths: vec!["mergelint.toml".to_owned()],
            ci: Vec::new(),
            span: None,
            proposed: Proposed {
                approvals: approvals
                    .iter()
                    .map(|(by, at)| Approval {
                        by: (*by).to_owned(),
                        at: sha(at),
                    })
                    .collect(),
                ..Proposed::default()
            },
            loosens: vec!["it turns mergelint/ci-passes from error to warn".to_owned()],
            records: Vec::new(),
            rejected: Vec::new(),
            lines: None,
        };
        evaluate(&change, &ruleset, &Answers::new())
            .findings
            .into_iter()
            .map(|finding| finding.message)
            .collect::<Vec<String>>()
    };
    let head = "b".repeat(40);
    assert_eq!(
        judged(None, &[("alice", "b")]),
        [
            "it loosens the rules every change is judged by: it turns mergelint/ci-passes from error to warn; that is a person's decision, so mergelint does not land it, and a person merges it on the forge"
        ]
    );
    let still = format!(
        "it loosens the rules every change is judged by: it turns mergelint/ci-passes from error to warn; that is a person's decision, so mergelint lands it only once alice, bob or carol approves it on the forge at {head}, and otherwise a person merges it there"
    );
    let people = Some("alice, bob ,carol");
    assert!(judged(people, &[("Bob", "b")]).is_empty());
    assert!(judged(people, &[("mallory", "b"), ("carol", "b")]).is_empty());
    assert_eq!(judged(people, &[]), std::slice::from_ref(&still));
    assert_eq!(
        judged(people, &[("alice", "a")]),
        std::slice::from_ref(&still)
    );
    assert_eq!(judged(people, &[("mallory", "b")]), [still]);
    assert!(judged(Some("alice"), &[("alice", "b")]).is_empty());
    assert_eq!(judged(Some(" , "), &[("alice", "b")]).len(), 1);
}

fn set(options: &[(&str, mergelint_model::Setting)]) -> Options {
    options
        .iter()
        .map(|(name, setting)| ((*name).to_owned(), setting.clone()))
        .collect()
}

fn text(value: &str) -> mergelint_model::Setting {
    mergelint_model::Setting::Text(value.to_owned())
}

fn shaped_found(
    rule: &str,
    options: Options,
    shape: impl FnOnce(&mut Change),
) -> Vec<(String, String)> {
    shaped_findings(rule, options, shape)
        .into_iter()
        .map(|finding| (finding.message, finding.action))
        .collect()
}

fn owed(
    rule: &str,
    options: Options,
    shape: impl FnOnce(&mut Change),
) -> Vec<mergelint_model::Role> {
    shaped_findings(rule, options, shape)
        .into_iter()
        .map(|finding| finding.owed_by)
        .collect()
}

fn shaped_findings(
    rule: &str,
    options: Options,
    shape: impl FnOnce(&mut Change),
) -> Vec<mergelint_model::Finding> {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let only = Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options,
    };
    let ruleset = registry.ruleset(&[], &[only]).unwrap();
    let mut change = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: String::new(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    };
    shape(&mut change);
    evaluate(&change, &ruleset, &Answers::new()).findings
}

#[test]
fn a_title_is_a_type_an_optional_scope_and_a_summary() {
    let titled = |title: &str, options: Options| {
        shaped_found("mergelint/conventional-title", options, |change| {
            change.title = title.to_owned();
        })
        .into_iter()
        .map(|(message, _)| message)
        .collect::<Vec<_>>()
    };
    for title in [
        "fix: stop the flicker",
        "feat(list): show the count",
        "refactor!: drop the old reader",
        "chore(deps)!: raise the minimum version",
        "Docs: say how to install",
    ] {
        assert!(titled(title, Options::new()).is_empty(), "{title}");
    }
    for untyped in [
        "Stop the flicker",
        "fix!(list): stop the flicker",
        "(list): stop the flicker",
        "fix it: stop the flicker",
    ] {
        assert_eq!(
            titled(untyped, Options::new()),
            [format!(
                "the title \"{untyped}\" does not begin with a type, as in \"fix: stop the flicker\" or \"fix(list)!: stop the flicker\""
            )],
            "{untyped}"
        );
    }
    assert_eq!(
        titled("feature: show the count", Options::new()),
        [
            "the title's type \"feature\" is not one of feat, fix, docs, style, refactor, perf, test, build, ci, chore, revert"
        ]
    );
    for scoped in ["fix(): stop", "fix(list: stop", "fix(a)(b): stop"] {
        assert_eq!(
            titled(scoped, Options::new()),
            [format!(
                "the scope in the title \"{scoped}\" is not in one pair of parentheses after the type, as in \"fix(list): stop the flicker\""
            )],
            "{scoped}"
        );
    }
    assert_eq!(
        titled("fix:  ", Options::new()),
        ["the title \"fix:  \" has no summary after its type"]
    );
    assert_eq!(
        titled("fix:stop the flicker", Options::new()),
        ["the title \"fix:stop the flicker\" has no space after the colon that ends its type"]
    );
    assert!(
        titled("chore: tidy", set(&[("types", text(" , "))])).is_empty(),
        "no types named leaves the usual ones"
    );
    let hyphenated = set(&[("types", text("feat, hot-fix, hot_fix, 修正"))]);
    for title in [
        "hot-fix(api): stop the crash",
        "HOT_FIX: stop it",
        "修正: 直す",
    ] {
        assert!(titled(title, hyphenated.clone()).is_empty(), "{title}");
    }
    let ours = set(&[("types", text("feat, fix , docs"))]);
    assert!(titled("docs: say how to install", ours.clone()).is_empty());
    assert_eq!(
        shaped_found("mergelint/conventional-title", ours, |change| {
            change.title = "chore: tidy".to_owned();
        }),
        [(
            "the title's type \"chore\" is not one of feat, fix, docs".to_owned(),
            "retitle the change as `type: summary`, with one of feat, fix, docs as the type"
                .to_owned()
        )]
    );
    use mergelint_model::Setting;
    let plain = set(&[
        ("scope", Setting::Flag(false)),
        ("breaking", Setting::Flag(false)),
    ]);
    assert!(titled("fix: stop the flicker", plain.clone()).is_empty());
    for (title, problem) in [
        ("feat(list): show the count", "has a scope"),
        ("fix(): stop", "has a scope"),
        (
            "refactor!: drop the old reader",
            "marks a breaking change with `!`",
        ),
    ] {
        assert_eq!(
            titled(title, plain.clone()),
            [format!(
                "the title \"{title}\" {problem}, which titles here do not take"
            )],
            "{title}"
        );
    }
    assert_eq!(
        titled(
            "chore(deps)!: raise it",
            set(&[("breaking", Setting::Flag(false))])
        ),
        [
            "the title \"chore(deps)!: raise it\" marks a breaking change with `!`, which titles here do not take"
        ]
    );
    assert!(
        titled(
            "feat(list): show the count",
            set(&[
                ("scope", Setting::Flag(true)),
                ("breaking", Setting::Flag(false))
            ])
        )
        .is_empty()
    );
    for refused in ["scope", "breaking"] {
        assert_eq!(
            titled("Stop the flicker", set(&[(refused, Setting::Flag(false))])),
            [
                "the title \"Stop the flicker\" does not begin with a type, as in \"fix: stop the flicker\""
            ],
            "{refused}"
        );
    }
}

#[test]
fn a_change_touches_no_more_paths_than_the_repository_allows() {
    let touching = |paths: usize, options: Options| {
        shaped_found("mergelint/small-change", options, |change| {
            change.paths = (0..paths).map(|at| format!("src/{at}.rs")).collect();
        })
    };
    assert!(touching(30, Options::new()).is_empty());
    assert_eq!(
        touching(31, Options::new()),
        [(
            "the change touches 31 paths; the limit is 30".to_owned(),
            "split it into changes that each do one thing, and land them one by one".to_owned()
        )]
    );
    let ours = set(&[("max_paths", mergelint_model::Setting::Number(5))]);
    assert!(touching(5, ours.clone()).is_empty());
    assert_eq!(
        touching(6, ours)[0].0,
        "the change touches 6 paths; the limit is 5"
    );
    let below = set(&[("max_paths", mergelint_model::Setting::Number(-3))]);
    assert!(touching(0, below.clone()).is_empty());
    assert_eq!(
        touching(1, below)[0].0,
        "the change touches 1 paths; the limit is 0"
    );
}

#[test]
fn a_description_of_several_changes_is_asked_to_be_split() {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let ruleset = registry
        .ruleset(
            &[],
            &[Level {
                rule: RuleId::parse("mergelint/one-behaviour").unwrap(),
                severity: Severity::Warn,
                options: Options::new(),
            }],
        )
        .unwrap();
    let mut described = Change {
        head: sha("b"),
        author: Actor::Agent("worker".to_owned()),
        title: "fix: stop the flicker and add search".to_owned(),
        body: "The list flickered. Search is new.".to_owned(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    };
    let questions = ruleset.questions(&described);
    assert_eq!(
        questions[0].state,
        "fix: stop the flicker and add search\n\nThe list flickered. Search is new."
    );
    let answered = |probability: f64| -> Answers {
        [(
            RuleId::parse("mergelint/one-behaviour").unwrap(),
            Ok(mergelint_model::Answer::Likelihood(
                mergelint_model::Likelihood::from_probability(probability).unwrap(),
            )),
        )]
        .into_iter()
        .collect()
    };
    let findings = evaluate(&described, &ruleset, &answered(0.03)).findings;
    assert_eq!(
        findings
            .iter()
            .map(|finding| (finding.message.as_str(), finding.action.as_str()))
            .collect::<Vec<_>>(),
        [(
            "the description describes several changes that could each stand alone",
            "split the change into pull requests that each change one behaviour, and land them one by one"
        )]
    );
    described.title = "fix: stop the flicker".to_owned();
    assert!(
        evaluate(&described, &ruleset, &answered(0.97))
            .findings
            .is_empty()
    );
}

#[test]
fn a_head_lacks_no_more_commits_of_the_default_branch_than_the_repository_allows() {
    let lacking = |behind: Option<Result<u64, String>>, options: Options| {
        shaped_found("mergelint/up-to-date", options, |change| {
            change.proposed.default_branch = Some("main".to_owned());
            change.proposed.behind = behind;
        })
    };
    assert!(lacking(Some(Ok(0)), Options::new()).is_empty());
    assert_eq!(
        lacking(Some(Ok(1)), Options::new()),
        [(
            "the head lacks 1 commit of main; this repository allows 0 commits".to_owned(),
            "bring main into the change, by a rebase or a merge, push, then run `mergelint check <change>`".to_owned()
        )]
    );
    let ours = set(&[("behind_at_most", mergelint_model::Setting::Number(3))]);
    assert!(lacking(Some(Ok(3)), ours.clone()).is_empty());
    assert_eq!(
        lacking(Some(Ok(4)), ours)[0].0,
        "the head lacks 4 commits of main; this repository allows 3 commits"
    );
    assert_eq!(
        lacking(
            Some(Err("GitHub could not compare them".to_owned())),
            Options::new()
        )[0]
        .0,
        "how many commits of main the head lacks is not known: GitHub could not compare them"
    );
    assert!(
        lacking(None, Options::new()).is_empty(),
        "a change already landed is not asked"
    );
    let owed_when = |behind: Result<u64, String>| {
        owed("mergelint/up-to-date", Options::new(), |change| {
            change.proposed.behind = Some(behind);
        })
    };
    assert_eq!(owed_when(Ok(1)), [mergelint_model::Role::Author]);
    assert_eq!(
        owed_when(Err("not compared".to_owned())),
        [mergelint_model::Role::Nobody]
    );
    let negative = set(&[("behind_at_most", mergelint_model::Setting::Number(-1))]);
    assert!(lacking(Some(Ok(0)), negative.clone()).is_empty());
    assert_eq!(
        lacking(Some(Ok(1)), negative)[0].0,
        "the head lacks 1 commit of main; this repository allows 0 commits"
    );
}

fn added(path: &str, lines: &[&str]) -> mergelint_model::FileLines {
    mergelint_model::FileLines {
        path: path.to_owned(),
        added: lines.iter().map(|line| (*line).to_owned()).collect(),
        removed: Vec::new(),
        left_out: false,
    }
}

#[test]
fn a_line_that_keeps_a_test_from_running_is_found_in_the_languages_it_knows() {
    let adding = |files: Vec<mergelint_model::FileLines>, options: Options| {
        shaped_found("mergelint/tests-not-skipped", options, |change| {
            change.lines = Some(Ok(files));
        })
        .into_iter()
        .map(before_the_decision)
        .collect::<Vec<_>>()
    };
    for (path, line) in [
        ("src/list.rs", "    #[ignore]"),
        ("src/list.rs", "#[ignore = \"flaky\"]"),
        ("ui/list.test.ts", "  it.skip(\"shows the count\", () => {"),
        ("ui/list.test.ts", "describe.only(\"list\", () => {"),
        (
            "ui/list.test.tsx",
            "test.skip.each([1, 2])(\"%d\", (n) => {",
        ),
        ("ui/list.spec.js", "xit(\"shows\", () => {"),
        ("ui/list.spec.mjs", "fdescribe(\"list\", () => {"),
        ("tests/test_list.py", "@pytest.mark.skip(reason=\"later\")"),
        ("tests/test_list.py", "@pytest.mark.skip"),
        ("tests/test_list.py", "    @unittest.skip(\"later\")"),
        (
            "tests/test_list.py",
            "        self.skipTest(\"no network\")",
        ),
        ("list_test.go", "\tt.Skip(\"later\")"),
        ("list_test.go", "\tb.Skip(\"later\")"),
        ("list_test.go", "\tf.Skip(\"later\")"),
        ("tests/test_list.py", "    pytest.skip(\"no network\")"),
        ("ui/list.test.js", "context.skip(\"when empty\", () => {"),
        ("ui/list.test.js", "suite.only(\"list\", () => {"),
        ("ui/list.test.jsx", "xtest(\"shows\", () => {"),
        ("ui/list.test.cjs", "xcontext(\"when empty\", () => {"),
        ("ui/list.test.mts", "fit(\"shows\", () => {"),
        ("ui/list.test.cts", "fcontext(\"when empty\", () => {"),
        ("ui/list.test.ts", "xdescribe(\"list\", () => {"),
        ("ui/list.test.ts", "it.only`shows ${1}`"),
        (
            "Tests/ListTests.swift",
            "    @Test(.disabled(\"flaky\")) func showsTheCount() {",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(\"shows the count\", .disabled)",
        ),
        ("Tests/ListTests.swift", "@Suite(.serialized, .disabled())"),
        ("Tests/ListTests.swift", "        throw XCTSkip(\"later\")"),
        (
            "Tests/ListTests.swift",
            "@Test(.disabled(\"flaky (sometimes)\")) func shows() {",
        ),
    ] {
        assert_eq!(
            adding(vec![added(path, &[line])], Options::new())
                .into_iter()
                .map(|(message, _)| message)
                .collect::<Vec<_>>(),
            [format!(
                "the change keeps tests from running: {path} adds `{}`",
                line.trim()
            )],
            "{path}: {line}"
        );
    }
    for (path, line) in [
        ("src/list.rs", "    // #[ignore] stays out"),
        ("src/list.rs", "    let shown = \"#[ignore]\";"),
        ("ui/list.test.ts", "  it(\"shows the count\", () => {"),
        ("ui/list.test.ts", "  const skipped = items.skip(2);"),
        ("ui/list.test.ts", "  itemize(\"list\")"),
        ("docs/testing.md", "it.only(\"never in a change\")"),
        ("tests/test_list.py", "    # @pytest.mark.skip"),
        (
            "tests/test_list.py",
            "@pytest.mark.skipif(sys.platform == \"win32\", reason=\"\")",
        ),
        (
            "tests/test_list.py",
            "    @unittest.skipIf(sys.platform == \"win32\", \"no fork\")",
        ),
        (
            "tests/test_list.py",
            "    @unittest.skipUnless(hasattr(os, \"fork\"), \"no fork\")",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(.disabled(if: isWindows)) func forks() {",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(.enabled(if: hasFork)) func forks() {",
        ),
        (
            "Tests/ListTests.swift",
            "        try XCTSkipIf(isWindows, \"no fork\")",
        ),
        (
            "Tests/ListTests.swift",
            "        try XCTSkipUnless(hasFork)",
        ),
        (
            "Tests/ListTests.swift",
            "    @Test func disabledRowsAreGrey() {",
        ),
        (
            "Tests/ListTests.swift",
            "    @Test(.tags(.disabledState)) func greys() {",
        ),
        ("Tests/ListTests.swift", "    // @Test(.disabled) later"),
        (
            "Tests/ListTests.swift",
            "@Test(.disabled { isWindows }) func forks() {",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(.disabled(\"no fork (yet)\") { isWindows }) func forks() {",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(.disabled(Comment(rawValue: \"x\")) { isWindows }) func forks() {",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(.disabled(\"flaky :(\") { isWindows }) func forks() {",
        ),
        (
            "Tests/ListTests.swift",
            "@Test(\"shows .disabled rows, \\\".disabled\\\" too\") func showsRows() {",
        ),
        ("ui/list.test.ts", "  it.skipIf(windows)(\"forks\", () => {"),
        ("ui/list.test.ts", "  test.runIf(linux)(\"forks\", () => {"),
        ("list_test.go", "\tt.Run(\"shows\", func(t *testing.T) {"),
    ] {
        assert!(
            adding(vec![added(path, &[line])], Options::new()).is_empty(),
            "{path}: {line}"
        );
    }
    let mut removed = added("src/list.rs", &[]);
    removed.removed = vec!["    #[ignore]".to_owned()];
    assert!(adding(vec![removed], Options::new()).is_empty());
    let long = format!("it.only(\"{}\", () => {{", "x".repeat(100));
    assert_eq!(
        adding(vec![added("a.test.ts", &[&long])], Options::new())[0].0,
        format!(
            "the change keeps tests from running: a.test.ts adds `it.only(\"{}…`",
            "x".repeat(71)
        )
    );
    let moved = |path: &str, line: &str| mergelint_model::FileLines {
        path: path.to_owned(),
        added: Vec::new(),
        removed: vec![line.to_owned()],
        left_out: false,
    };
    assert!(
        adding(
            vec![
                moved("src/list.rs", "    #[ignore]"),
                added("tests/list.rs", &["#[ignore]"]),
            ],
            Options::new()
        )
        .is_empty(),
        "a skip moved to another file, or indented anew, is not a new one"
    );
    assert_eq!(
        adding(
            vec![
                moved("src/list.rs", "#[ignore]"),
                added("src/list.rs", &["#[ignore]", "    #[ignore]"]),
            ],
            Options::new()
        )[0]
        .0,
        "the change keeps tests from running: src/list.rs adds `#[ignore]`"
    );
}

#[test]
fn skipping_a_test_is_a_persons_decision_and_lines_left_out_are_not_taken_as_clean() {
    use mergelint_model::{Approval, FileLines};
    let head = sha("b");
    let judged = |files: Vec<FileLines>, options: Options, approver: Option<&str>| {
        shaped_found("mergelint/tests-not-skipped", options, |change| {
            change.lines = Some(Ok(files));
            change.proposed.approvals = approver
                .map(|by| Approval {
                    by: by.to_owned(),
                    at: sha("b"),
                })
                .into_iter()
                .collect();
        })
    };
    let ignoring = || vec![added("src/list.rs", &["#[ignore]"])];
    assert_eq!(
        judged(ignoring(), Options::new(), Some("alice")),
        [(
            "the change keeps tests from running: src/list.rs adds `#[ignore]`; skipping a test is a person's decision, so mergelint does not land the change, and a person merges it on the forge; if that was not meant, take out what keeps them from running".to_owned(),
            String::new()
        )]
    );
    let people = set(&[("people", text("alice, bob"))]);
    assert_eq!(
        judged(ignoring(), people.clone(), None)[0].0,
        format!(
            "the change keeps tests from running: src/list.rs adds `#[ignore]`; skipping a test is a person's decision, so mergelint lands the change only once alice or bob approves it on the forge at {head}, and otherwise a person merges it there; if that was not meant, take out what keeps them from running"
        )
    );
    assert!(judged(ignoring(), people.clone(), Some("Bob")).is_empty());
    assert_eq!(
        judged(
            vec![
                FileLines::left_out("src/huge.rs"),
                FileLines::left_out("logo.png")
            ],
            people.clone(),
            None
        ),
        [(
            format!(
                "the forge left out the lines of src/huge.rs, so whether they keep a test from running is not known; mergelint lands the change once alice or bob approves it on the forge at {head}"
            ),
            String::new()
        )]
    );
    assert_eq!(
        shaped_found("mergelint/tests-not-skipped", Options::new(), |change| {
            change.lines = Some(Err("GitHub could not be reached".to_owned()));
        })[0]
            .0,
        "the lines the change adds and removes are not known, so neither is whether it keeps a test from running: GitHub could not be reached; a person reads them and merges the change on the forge"
    );
    assert!(
        shaped_found("mergelint/tests-not-skipped", Options::new(), |_| {}).is_empty(),
        "a change already landed is not asked"
    );
    let owed_for = |files: Vec<FileLines>| {
        owed("mergelint/tests-not-skipped", Options::new(), |change| {
            change.lines = Some(Ok(files));
        })
    };
    assert_eq!(owed_for(ignoring()), [mergelint_model::Role::Nobody]);
    assert_eq!(
        owed_for(vec![FileLines::left_out("src/huge.rs")]),
        [mergelint_model::Role::Nobody]
    );
    assert_eq!(
        judged(
            vec![
                added("src/list.rs", &["#[ignore]"]),
                FileLines::left_out("tests/huge.rs")
            ],
            Options::new(),
            None
        ),
        [(
            "the forge left out the lines of tests/huge.rs, so whether they keep a test from running is not known; a person reads them and merges the change on the forge".to_owned(),
            String::new()
        )],
        "the skip may have moved here from the file left out"
    );
}

fn before_the_decision((message, action): (String, String)) -> (String, String) {
    let found = [
        "skipping a test",
        "taking a test away",
        "silencing a linter",
    ]
    .iter()
    .find_map(|deciding| message.split_once(&format!("; {deciding} is a person's decision")))
    .map_or(message.as_str(), |(found, _)| found)
    .to_owned();
    (found, action)
}

fn changed(path: &str, added: &[&str], removed: &[&str]) -> mergelint_model::FileLines {
    mergelint_model::FileLines {
        path: path.to_owned(),
        added: added.iter().map(|line| (*line).to_owned()).collect(),
        removed: removed.iter().map(|line| (*line).to_owned()).collect(),
        left_out: false,
    }
}

#[test]
fn a_change_takes_away_no_more_tests_than_it_adds_wherever_they_move() {
    let judged = |files: Vec<mergelint_model::FileLines>| {
        shaped_found("mergelint/tests-not-removed", Options::new(), |change| {
            change.lines = Some(Ok(files));
        })
        .into_iter()
        .map(before_the_decision)
        .collect::<Vec<_>>()
    };
    assert!(
        judged(vec![
            changed("src/list.rs", &[], &["    #[test]", "    fn shows() {}"]),
            changed("tests/list.rs", &["#[test]", "fn shows() {}"], &[]),
        ])
        .is_empty(),
        "a test moved to another file"
    );
    assert!(
        judged(vec![changed(
            "tests/test_list.py",
            &["def test_shows_the_count():"],
            &["def test_shows():"]
        )])
        .is_empty(),
        "a test renamed"
    );
    assert_eq!(
        judged(vec![changed(
            "ui/list.test.ts",
            &["it.skip(\"shows\", () => {"],
            &["it(\"shows\", () => {"]
        )])[0]
            .0,
        "the change takes away 1 test and adds 0: fewer in ui/list.test.ts",
        "a script's test turned into a skip no longer runs as a test"
    );
    assert_eq!(
        judged(vec![
            changed(
                "src/list.rs",
                &["#[tokio::test]"],
                &["    #[test]", "    #[test]  ", "    // #[test]"]
            ),
            changed(
                "ui/list.test.ts",
                &[],
                &["  test(`shows`, () => {", "  xit(\"hides\")"]
            ),
            changed("list_test.go", &["func TestShows(t *testing.T) {"], &[]),
            changed("docs/testing.md", &[], &["#[test]"]),
            changed(
                "tests/test_list.py",
                &["async def test_shows():"],
                &["def test_shows():"]
            ),
            changed(
                "ui/list.spec.js",
                &["fit(\"shows\", () => {"],
                &["xtest(\"shows\")"]
            ),
        ]),
        [(
            "the change takes away 4 tests and adds 3: fewer in src/list.rs, ui/list.test.ts"
                .to_owned(),
            String::new()
        )]
    );
    assert_eq!(
        shaped_found("mergelint/tests-not-removed", Options::new(), |change| {
            change.lines = Some(Ok(vec![changed(
                "list_test.go",
                &[],
                &["func TestShows(t *testing.T) {"],
            )]));
        })[0]
            .0,
        "the change takes away 1 test and adds 0: fewer in list_test.go; taking a test away is a person's decision, so mergelint does not land the change, and a person merges it on the forge; if that was not meant, put the tests back"
    );
    assert_eq!(
        judged(vec![changed(
            "list_test.go",
            &[],
            &["func TestShows(t *testing.T) {"]
        )])[0]
            .0,
        "the change takes away 1 test and adds 0: fewer in list_test.go"
    );
    assert_eq!(
        judged(vec![mergelint_model::FileLines::left_out(
            "tests/test_huge.py"
        )])[0]
            .0,
        "the forge left out the lines of tests/test_huge.py, so whether they take a test away is not known; a person reads them and merges the change on the forge"
    );
    assert_eq!(
        owed("mergelint/tests-not-removed", Options::new(), |change| {
            change.lines = Some(Ok(vec![changed(
                "list_test.go",
                &[],
                &["func TestShows(t *testing.T) {"],
            )]));
        }),
        [mergelint_model::Role::Nobody]
    );
    assert_eq!(
        judged(vec![
            changed("src/list.rs", &[], &["    #[test]"]),
            mergelint_model::FileLines::left_out("tests/list.rs"),
        ]),
        [(
            "the forge left out the lines of tests/list.rs, so whether they take a test away is not known; a person reads them and merges the change on the forge".to_owned(),
            String::new()
        )],
        "a test may have moved to the file left out"
    );
    assert!(
        shaped_found(
            "mergelint/tests-not-removed",
            set(&[("people", text("alice"))]),
            |change| {
                change.lines = Some(Ok(vec![changed(
                    "list_test.go",
                    &[],
                    &["func TestShows(t *testing.T) {"],
                )]));
                change.proposed.approvals = vec![mergelint_model::Approval {
                    by: "alice".to_owned(),
                    at: sha("b"),
                }];
            }
        )
        .is_empty(),
        "one of the people approves taking it away"
    );
    assert!(
        judged(vec![changed(
            "ui/list.test.ts",
            &[
                "test.each([1, 2])(\"%d\", (n) => {",
                "test.each`a | b`(\"x\", () => {",
                "it.concurrent(\"x\", async () => {",
                "test.sequential(\"x\", () => {",
                "test.for([1])(\"%d\", (n) => {",
                "test.concurrent.each([1])(\"%d\", async (n) => {",
                "test(\"x\", { skip: true }, () => {",
            ],
            &[
                "it(\"0\", () => {",
                "it(\"1\", () => {",
                "it(\"2\", () => {",
                "it(\"3\", () => {",
                "it(\"4\", () => {",
                "it(\"5\", () => {",
                "it(\"6\", () => {",
            ]
        )])
        .is_empty(),
        "each form that runs as a test counts, so none taken away is left over"
    );
    for not_counted in [
        "test.each<number>([1])(\"%d\", (n) => {",
        "it.only(\"x\", () => {",
        "test.failing(\"x\", () => {",
        "test.fails(\"x\", () => {",
        "test.skip.each([1])(\"%d\", (n) => {",
        "test.skipIf(slow)(\"x\", () => {",
        "test.runIf(fast)(\"x\", () => {",
        "test.todo(\"x\")",
        "test.concurrent.todo(\"x\")",
        "test.concurrent.skip(\"x\", async () => {",
        "xit(\"x\", () => {",
        "xtest(\"x\", () => {",
        "fit(\"x\", () => {",
        "test.describe(\"x\", () => {",
        "test.beforeEach(() => {",
        "it.next();",
    ] {
        assert_eq!(
            judged(vec![changed(
                "ui/list.test.ts",
                &[not_counted],
                &["it(\"x\", () => {"]
            )])[0]
                .0,
            "the change takes away 1 test and adds 0: fewer in ui/list.test.ts",
            "{not_counted}"
        );
    }
    assert!(
        judged(vec![changed(
            "src/list.rs",
            &["#[test] fn shows() {}"],
            &["    #[test]"]
        )])
        .is_empty(),
        "an attribute on the line of its function"
    );
    assert!(
        judged(vec![changed(
            "src/list.rs",
            &["#[test]#[should_panic]"],
            &["#[test]"]
        )])
        .is_empty(),
        "an attribute followed by another"
    );
    assert!(
        judged(vec![changed(
            "src/list.rs",
            &["#[test]fn shows() {}"],
            &["    #[test]"]
        )])
        .is_empty(),
        "an attribute with its function right after it"
    );
    assert!(
        judged(vec![
            changed(
                "Tests/ListTests.swift",
                &[],
                &["    func testShowsTheCount() {", "    @Test func hides() {"]
            ),
            changed(
                "Tests/ListSuite.swift",
                &[
                    "    @Test(\"shows the count\") func showsTheCount() {",
                    "@Test"
                ],
                &[]
            ),
        ])
        .is_empty(),
        "an XCTest test moved to Swift Testing, and a test moved to another file"
    );
    assert_eq!(
        judged(vec![changed(
            "Tests/ListTests.swift",
            &[
                "    func showsTheCount() {",
                "    @Testable func helper() {"
            ],
            &["    func testShowsTheCount() {"]
        )])[0]
            .0,
        "the change takes away 1 test and adds 0: fewer in Tests/ListTests.swift"
    );
    assert_eq!(
        judged(vec![mergelint_model::FileLines::left_out("Tests/Huge.swift")]),
        [(
            "the forge left out the lines of Tests/Huge.swift, so whether they take a test away is not known; a person reads them and merges the change on the forge".to_owned(),
            String::new()
        )],
        "a Swift file whose lines are left out may hide a test taken away"
    );
}

#[test]
fn a_test_turned_into_one_that_does_not_run_or_passes_when_it_fails_is_found_with_both_line_rules_on()
 {
    let registry = Registry::with([mergelint_plugin_mergelint::plugin()]).unwrap();
    let on = |rule: &str| Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let ruleset = registry
        .ruleset(
            &[],
            &[
                on("mergelint/tests-not-skipped"),
                on("mergelint/tests-not-removed"),
            ],
        )
        .unwrap();
    for turned in [
        "test.skipIf(true)(\"x\", () => {",
        "test.runIf(false)(\"x\", () => {",
        "test.concurrent.skip(\"x\", async () => {",
        "test.fails(\"x\", () => {",
    ] {
        let change = Change {
            head: sha("b"),
            author: Actor::Agent("worker".to_owned()),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            loosens: Vec::new(),
            records: Vec::new(),
            rejected: Vec::new(),
            lines: Some(Ok(vec![changed(
                "ui/list.test.ts",
                &[turned],
                &["test(\"x\", () => {"],
            )])),
        };
        assert!(
            evaluate(&change, &ruleset, &Answers::new()).blocked(),
            "{turned}"
        );
    }
}

#[test]
fn a_line_that_silences_a_linter_is_found_in_the_languages_it_knows() {
    let adding = |path: &str, line: &str| {
        shaped_found("mergelint/lints-not-silenced", Options::new(), |change| {
            change.lines = Some(Ok(vec![added(path, &[line])]));
        })
        .into_iter()
        .map(|found| before_the_decision(found).0)
        .collect::<Vec<_>>()
    };
    for (path, line) in [
        ("src/list.rs", "#[allow(dead_code)]"),
        ("src/lib.rs", "#![allow(clippy::unwrap_used)]"),
        ("src/list.rs", "    #[expect(unused)]"),
        ("ui/list.ts", "// eslint-disable-next-line no-console"),
        ("ui/list.tsx", "  const shown = items as any; // @ts-ignore"),
        ("ui/list.ts", "/* eslint-disable */"),
        ("ui/list.js", "// @ts-expect-error the types are wrong"),
        ("ui/list.ts", "// biome-ignore lint/style: later"),
        ("tools/list.py", "import os  # noqa: F401"),
        ("tools/list.py", "shown = items  # type: ignore[assignment]"),
        ("tools/list.py", "x = 1  # NOQA"),
        ("tools/list.py", "shown = items  # type:ignore"),
        ("tools/list.py", "import os  # pylint:disable=unused-import"),
        (
            "ui/list.ts",
            "const shown = \"// eslint-disable, taken for a comment\";",
        ),
        ("list.go", "\tdefer f.Close() //nolint:errcheck"),
        ("src/main.rs", "#![expect(clippy::print_stdout)]"),
        ("ui/list.ts", "// @ts-nocheck"),
        ("ui/list.mjs", "/* oxlint-disable no-console */"),
        (
            "tools/list.py",
            "import os  # pylint: disable=unused-import",
        ),
        (
            "tools/list.py",
            "shown = items  # pyright: ignore[reportGeneralTypeIssues]",
        ),
        ("Sources/List.swift", "// swiftlint:disable force_cast"),
        (
            "Sources/List.swift",
            "    let shown = items as! [Row] // swiftlint:disable:this force_cast",
        ),
        (
            "Sources/List.swift",
            "/* swiftlint:disable:next line_length */",
        ),
    ] {
        assert_eq!(
            adding(path, line),
            [format!(
                "the change silences linters: {path} adds `{}`",
                line.trim()
            )],
            "{path}: {line}"
        );
    }
    for (path, line) in [
        ("src/list.rs", "    // #[allow(dead_code)] is not for us"),
        ("src/list.rs", "    let rule = \"#[allow(dead_code)]\";"),
        ("ui/list.ts", "  const disabled = eslintDisable;"),
        ("ui/list.ts", "  const rule = \"eslint-disable\";"),
        ("ui/list.ts", "  const ignore = \"@ts-ignore\";"),
        ("tools/list.py", "noqa = True"),
        ("list.go", "\t// nolint is not a directive with a space"),
        ("docs/lint.md", "// eslint-disable"),
        ("Sources/List.swift", "    // swiftlint:enable force_cast"),
        ("Sources/List.swift", "    let rule = swiftlintDisable"),
    ] {
        assert!(adding(path, line).is_empty(), "{path}: {line}");
    }
    assert_eq!(
        shaped_found("mergelint/lints-not-silenced", Options::new(), |change| {
            change.lines = Some(Ok(vec![added("src/list.rs", &["#[allow(dead_code)]"])]));
        })[0]
            .0,
        "the change silences linters: src/list.rs adds `#[allow(dead_code)]`; silencing a linter is a person's decision, so mergelint does not land the change, and a person merges it on the forge; if that was not meant, take it out and fix what the linter found"
    );
    assert_eq!(
        owed("mergelint/lints-not-silenced", Options::new(), |change| {
            change.lines = Some(Ok(vec![added("src/list.rs", &["#[allow(dead_code)]"])]));
        }),
        [mergelint_model::Role::Nobody]
    );
    assert!(
        shaped_found("mergelint/lints-not-silenced", Options::new(), |change| {
            change.lines = Some(Ok(vec![changed(
                "src/list.rs",
                &["    #[allow(dead_code)]"],
                &["#[allow(dead_code)]"],
            )]));
        })
        .is_empty(),
        "a silencing line that was already there, indented anew"
    );
    assert!(
        shaped_found(
            "mergelint/lints-not-silenced",
            set(&[("people", text("alice"))]),
            |change| {
                change.lines = Some(Ok(vec![added("src/list.rs", &["#[allow(dead_code)]"])]));
                change.proposed.approvals = vec![mergelint_model::Approval {
                    by: "alice".to_owned(),
                    at: sha("b"),
                }];
            }
        )
        .is_empty(),
        "one of the people approves silencing it"
    );
    let silencing = |files: Vec<mergelint_model::FileLines>| {
        shaped_found("mergelint/lints-not-silenced", Options::new(), |change| {
            change.lines = Some(Ok(files));
        })
        .into_iter()
        .map(|(message, _)| message)
        .collect::<Vec<_>>()
    };
    let left_out = "the forge left out the lines of src/huge.rs, so whether they silence a linter is not known; a person reads them and merges the change on the forge";
    assert_eq!(
        silencing(vec![mergelint_model::FileLines::left_out("src/huge.rs")]),
        [left_out]
    );
    assert_eq!(
        silencing(vec![
            added("src/list.rs", &["#[allow(dead_code)]"]),
            mergelint_model::FileLines::left_out("src/huge.rs"),
        ]),
        [left_out],
        "the line may have moved from the file left out"
    );
    assert_eq!(
        shaped_found("mergelint/lints-not-silenced", Options::new(), |change| {
            change.lines = Some(Err("GitHub could not be reached".to_owned()));
        })[0]
            .0,
        "the lines the change adds and removes are not known, so neither is whether it silences a linter: GitHub could not be reached; a person reads them and merges the change on the forge"
    );
    assert!(
        shaped_found("mergelint/lints-not-silenced", Options::new(), |_| {}).is_empty(),
        "a change already landed is not asked"
    );
}
