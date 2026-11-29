use mergelint_engine::{Next, Report, next};
use mergelint_model::{Finding, Role, RuleId, Severity};

fn finding(severity: Severity, owed_by: Role, word: &str) -> Finding {
    Finding {
        rule: RuleId::parse("sample/rule").unwrap(),
        severity,
        message: format!("{word} is missing"),
        owed_by,
        action: format!("add {word}"),
        held_by: None,
        last: false,
    }
}

fn after(findings: Vec<Finding>) -> Next {
    next(&Report { findings })
}

fn act(who: Role, word: &str) -> Next {
    Next::Do {
        who,
        action: format!("add {word}"),
        because: format!("{word} is missing"),
        held_by: None,
    }
}

#[test]
fn nothing_that_stops_the_merge_means_done() {
    assert_eq!(after(Vec::new()), Next::Done);
    let warned = vec![finding(Severity::Warn, Role::Author, "polish")];
    assert_eq!(after(warned), Next::Done);
}

#[test]
fn the_author_acts_before_anyone_waits_or_verifies() {
    let findings = vec![
        finding(Severity::Error, Role::Verifier, "verdict"),
        finding(Severity::Error, Role::Nobody, "ci"),
        finding(Severity::Error, Role::Author, "checks"),
        finding(Severity::Error, Role::Author, "heading"),
    ];
    assert_eq!(after(findings), act(Role::Author, "checks"));
}

#[test]
fn what_nobody_here_can_do_is_waited_for_before_a_verifier_is_asked() {
    let findings = vec![
        finding(Severity::Error, Role::Verifier, "verdict"),
        finding(Severity::Error, Role::Nobody, "ci"),
    ];
    assert_eq!(
        after(findings),
        Next::Wait {
            because: "ci is missing".to_owned()
        }
    );
}

#[test]
fn the_verifier_acts_when_nothing_else_is_owed() {
    let findings = vec![
        finding(Severity::Warn, Role::Author, "polish"),
        finding(Severity::Error, Role::Verifier, "verdict"),
    ];
    assert_eq!(after(findings), act(Role::Verifier, "verdict"));
}

#[test]
fn what_comes_after_the_rest_waits_for_the_author_and_a_verifier_and_not_for_anyone_else() {
    let draft = Finding {
        last: true,
        ..finding(Severity::Error, Role::Author, "readiness")
    };
    let ready = Next::Do {
        who: Role::Author,
        action: "add readiness".to_owned(),
        because: "readiness is missing".to_owned(),
        held_by: None,
    };
    assert_eq!(after(vec![draft.clone()]), ready);
    assert_eq!(
        after(vec![
            draft.clone(),
            finding(Severity::Error, Role::Verifier, "verdict")
        ]),
        act(Role::Verifier, "verdict")
    );
    assert_eq!(
        after(vec![
            finding(Severity::Error, Role::Author, "checks"),
            draft.clone()
        ]),
        act(Role::Author, "checks")
    );
    assert_eq!(
        after(vec![finding(Severity::Error, Role::Nobody, "ci"), draft]),
        ready
    );
}
