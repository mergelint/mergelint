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
