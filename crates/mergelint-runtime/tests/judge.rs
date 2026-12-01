use mergelint_config::parse;
use mergelint_engine::{Asked, Judgment, Plugin, Registry, RuleDefinition};
use mergelint_model::{Actor, Change, Found, Likelihood, Options, Question, Severity, Sha, Wanted};
use mergelint_ports::{ChangeSource, Oracle, OracleError, SourceError};
use mergelint_runtime::{Askers, JudgeError, Outside, judge};

#[derive(Debug)]
struct OneChange;

impl ChangeSource for OneChange {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        if reference == "7" {
            Ok(Change {
                head: Sha::parse(&"b".repeat(40)).unwrap(),
                author: Actor::Agent("worker".to_owned()),
                title: "fix: stop the flicker".to_owned(),
                body: "The list flickered.".to_owned(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                loosens: Vec::new(),
                records: Vec::new(),
                rejected: Vec::new(),
            })
        } else {
            Err(SourceError(format!("no change {reference}")))
        }
    }
}

#[derive(Debug)]
struct Says(Option<f64>);

impl Oracle for Says {
    fn likelihood(&self, question: &Question) -> Result<Likelihood, OracleError> {
        assert_eq!(question.state, "The list flickered.");
        match self.0 {
            Some(probability) => Ok(Likelihood::from_probability(probability).unwrap()),
            None => Err(OracleError("unreachable".to_owned())),
        }
    }
}

fn unrecorded(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    if change.records.is_empty() {
        vec![Found::author(
            format!("nothing was recorded at {}", change.head),
            "record something",
        )]
    } else {
        Vec::new()
    }
}

fn body(change: &Change) -> String {
    change.body.clone()
}

fn registry() -> Registry {
    Registry::with([Plugin {
        name: "sample",
        rules: vec![
            RuleDefinition {
                name: "recorded",
                summary: "Something was recorded.",
                options: &[],
                judgment: Judgment::Facts(unrecorded),
            },
            RuleDefinition {
                name: "kind",
                summary: "The description is kind.",
                options: &[],
                judgment: Judgment::Answer(Asked {
                    ask: "Is this text kind?",
                    otherwise: "the description is not kind",
                    action: None,
                    state: body,
                }),
            },
        ],
        presets: Vec::new(),
    }])
    .unwrap()
}

fn alone() -> Outside<'static> {
    Outside {
        changes: &OneChange,
        askers: Askers {
            oracle: None,
            commands: None,
            process: None,
        },
    }
}

const ASKING: &str = "[rules]\n\"sample/kind\" = \"error\"\n";

#[test]
fn a_change_is_fetched_and_judged_by_the_rules_the_file_turns_on() {
    let config = parse("[rules]\n\"sample/recorded\" = \"error\"\n").unwrap();
    let report = judge(alone(), "7", &registry(), &config).unwrap().report;
    assert!(report.blocked());
    assert_eq!(
        report.findings[0].message,
        format!("nothing was recorded at {}", "b".repeat(40))
    );
}

#[test]
fn a_change_the_source_cannot_give_is_an_error_not_a_pass() {
    let config = parse("").unwrap();
    assert_eq!(
        judge(alone(), "8", &registry(), &config).unwrap_err(),
        JudgeError::Source(SourceError("no change 8".to_owned()))
    );
}

#[test]
fn a_file_naming_an_unknown_rule_is_refused_before_anything_is_fetched() {
    let config = parse("[rules]\n\"sample/missing\" = \"error\"\n").unwrap();
    assert!(matches!(
        judge(alone(), "8", &registry(), &config).unwrap_err(),
        JudgeError::Rules(_)
    ));
}

#[test]
fn a_rule_that_asks_warns_and_never_blocks_while_no_oracle_is_configured() {
    let config = parse(ASKING).unwrap();
    let report = judge(alone(), "7", &registry(), &config).unwrap().report;
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].severity, Severity::Warn);
    assert_eq!(
        report.findings[0].message,
        "not judged: no oracle answered \"Is this text kind?\""
    );
    assert!(!report.blocked());
}

#[test]
fn the_oracles_answer_decides_a_rule_that_asks() {
    let config = parse(ASKING).unwrap();
    let with = |oracle: &'static Says| Outside {
        changes: &OneChange,
        askers: Askers {
            oracle: Some(oracle),
            commands: None,
            process: None,
        },
    };
    let yes = judge(with(&Says(Some(0.9))), "7", &registry(), &config)
        .unwrap()
        .report;
    assert!(yes.findings.is_empty());
    let no = judge(with(&Says(Some(0.1))), "7", &registry(), &config)
        .unwrap()
        .report;
    assert!(no.blocked());
    let silent = judge(with(&Says(None)), "7", &registry(), &config)
        .unwrap()
        .report;
    assert_eq!(silent.findings[0].severity, Severity::Warn);
    assert_eq!(silent.findings[0].message, "not judged: unreachable");
    assert!(!silent.blocked());
}
