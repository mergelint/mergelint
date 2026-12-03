use mergelint_config::parse;
use mergelint_engine::{Asked, Fact, Judgment, Plugin, Registry, RuleDefinition};
use mergelint_model::{
    Actor, Change, FileLines, Found, Likelihood, Options, Question, Severity, Sha, Wanted,
};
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
                lines: None,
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

fn lagging(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    vec![Found::author(
        format!("{:?}", change.proposed.behind),
        "catch up",
    )]
}

fn listing(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    vec![Found::author(format!("{:?}", change.lines), "read them")]
}

#[derive(Debug, Default)]
struct Lagging {
    asked: std::cell::Cell<usize>,
    listed: std::cell::Cell<usize>,
}

impl ChangeSource for Lagging {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        OneChange.change(reference)
    }

    fn behind(&self, reference: &str, change: &Change) -> Result<u64, SourceError> {
        assert_eq!(
            (reference, change.head.as_str()),
            ("7", "b".repeat(40).as_str())
        );
        self.asked.set(self.asked.get() + 1);
        Ok(2)
    }

    fn lines(&self, reference: &str, _: &Change) -> Result<Vec<FileLines>, SourceError> {
        assert_eq!(reference, "7");
        self.listed.set(self.listed.get() + 1);
        Ok(vec![FileLines::left_out("src/list.rs")])
    }
}

fn registry() -> Registry {
    Registry::with([Plugin {
        name: "sample",
        rules: vec![
            RuleDefinition {
                name: "recorded",
                summary: "Something was recorded.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(unrecorded),
            },
            RuleDefinition {
                name: "lagging",
                summary: "Says how far behind the head is.",
                options: &[],
                reads: &[Fact::Behind],
                judgment: Judgment::Facts(lagging),
            },
            RuleDefinition {
                name: "listing",
                summary: "Says what lines the change adds.",
                options: &[],
                reads: &[Fact::Lines],
                judgment: Judgment::Facts(listing),
            },
            RuleDefinition {
                name: "kind",
                summary: "The description is kind.",
                options: &[],
                reads: &[],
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

#[test]
fn how_far_behind_a_change_is_is_asked_only_when_a_rule_in_force_reads_it() {
    let lagging = Lagging::default();
    let outside = Outside {
        changes: &lagging,
        askers: alone().askers,
    };
    let quiet = parse("[rules]\n\"sample/recorded\" = \"error\"\n").unwrap();
    judge(outside, "7", &registry(), &quiet).unwrap();
    assert_eq!(lagging.asked.get(), 0);
    let reading = parse("[rules]\n\"sample/lagging\" = \"error\"\n").unwrap();
    let said = |outside| {
        judge(outside, "7", &registry(), &reading)
            .unwrap()
            .report
            .findings
            .into_iter()
            .map(|finding| finding.message)
            .collect::<Vec<_>>()
    };
    assert_eq!(said(outside), ["Some(Ok(2))"]);
    assert_eq!(lagging.asked.get(), 1);
    assert_eq!(
        said(alone()),
        [
            "Some(Err(\"the forge does not say how many commits of the default branch the head lacks\"))"
        ]
    );
}

#[test]
fn the_lines_a_change_adds_are_asked_only_when_a_rule_in_force_reads_them() {
    let lagging = Lagging::default();
    let outside = Outside {
        changes: &lagging,
        askers: alone().askers,
    };
    let quiet = parse("[rules]\n\"sample/recorded\" = \"error\"\n").unwrap();
    judge(outside, "7", &registry(), &quiet).unwrap();
    assert_eq!(lagging.listed.get(), 0);
    let reading = parse("[rules]\n\"sample/listing\" = \"error\"\n").unwrap();
    let said = |outside| {
        judge(outside, "7", &registry(), &reading)
            .unwrap()
            .report
            .findings
            .into_iter()
            .map(|finding| finding.message)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        said(outside),
        [format!(
            "{:?}",
            Some(Ok::<_, String>(vec![FileLines::left_out("src/list.rs")]))
        )]
    );
    assert_eq!((lagging.listed.get(), lagging.asked.get()), (1, 0));
    assert_eq!(
        said(alone()),
        ["Some(Err(\"the forge does not give the lines a change adds and removes\"))"]
    );
}

#[derive(Debug)]
struct Onto(Option<Sha>);

impl ChangeSource for Onto {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        let mut change = OneChange.change(reference)?;
        change.proposed.onto = self.0.clone();
        Ok(change)
    }
}

#[derive(Debug)]
struct Runs(std::cell::Cell<usize>);

impl mergelint_ports::RuleCommand for Runs {
    fn judge(
        &self,
        _: &mergelint_model::RuleId,
        _: &str,
        _: &mergelint_model::Brief<'_>,
    ) -> Result<Vec<Found>, String> {
        self.0.set(self.0.get() + 1);
        Ok(Vec::new())
    }
}

#[test]
fn judging_as_land_would_refuses_as_land_does_while_the_forge_does_not_say_where_the_branch_is() {
    let config = parse(
        "[rule.\"team/merged\"]\nsummary = \"It compiles merged.\"\nrun = \"scripts/merged\"\nat = \"land\"\n",
    )
    .unwrap();
    let runs = Runs(std::cell::Cell::new(0));
    let outside = |changes: &'static Onto| Outside {
        changes,
        askers: Askers {
            oracle: None,
            commands: Some(&runs),
            process: None,
        },
    };
    static UNKNOWN: Onto = Onto(None);
    assert_eq!(
        mergelint_runtime::judge_as_landing(outside(&UNKNOWN), "7", &registry(), &config)
            .unwrap_err()
            .to_string(),
        "the forge does not say which commit the branch it lands on is at, so whether it moves while the rules' commands run cannot be told; land runs none of them and lands nothing until the forge says it, as GitHub does and a `[forge] command` does with \"onto\""
    );
    assert_eq!(runs.0.get(), 0);
    assert!(judge(outside(&UNKNOWN), "7", &registry(), &config).is_ok());
    static KNOWN: std::sync::LazyLock<Onto> =
        std::sync::LazyLock::new(|| Onto(Sha::parse(&"f".repeat(40)).ok()));
    assert!(
        mergelint_runtime::judge_as_landing(outside(&KNOWN), "7", &registry(), &config).is_ok()
    );
    assert_eq!(runs.0.get(), 1);
}
