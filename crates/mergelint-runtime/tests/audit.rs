use mergelint_config::parse;
use mergelint_engine::{Asked, Fact, Judgment, Plugin, Registry, RuleDefinition};
use mergelint_model::{
    Actor, Change, FileLines, Found, Likelihood, Options, Question, Sha, Wanted,
};
use mergelint_ports::{ChangeSource, Merged, MergedSource, Oracle, OracleError, SourceError};
use mergelint_runtime::{Askers, JudgeError, audit};
use std::cell::{Cell, RefCell};

fn change(body: &str) -> Change {
    Change {
        head: Sha::parse(&"b".repeat(40)).unwrap(),
        author: Actor::Agent("worker".to_owned()),
        title: String::new(),
        body: body.to_owned(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    }
}

fn read_while_open(mut change: Change) -> Change {
    change.proposed.behind = Some(Ok(5));
    change.proposed.onto = Sha::parse(&"f".repeat(40)).ok();
    change.lines = Some(Ok(Vec::new()));
    change
}

#[derive(Debug)]
struct History {
    asked: Cell<usize>,
    lines_asked: RefCell<Vec<String>>,
}

impl History {
    fn new() -> Self {
        Self {
            asked: Cell::new(0),
            lines_asked: RefCell::new(Vec::new()),
        }
    }
}

impl ChangeSource for History {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        Err(SourceError(format!(
            "audit does not read {reference} again"
        )))
    }

    fn lines(&self, reference: &str, _: &Change) -> Result<Vec<FileLines>, SourceError> {
        self.lines_asked.borrow_mut().push(reference.to_owned());
        Ok(vec![FileLines::left_out("huge.rs")])
    }
}

impl MergedSource for History {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        self.asked.set(limit);
        let merged = |reference: &str, change| Merged {
            reference: reference.to_owned(),
            title: format!("title of {reference}"),
            change,
            merged: None,
            landed_as: None,
            landed_ci: None,
        };
        Ok(vec![
            merged("#3", Ok(read_while_open(change("explained")))),
            merged("#2", Ok(change(""))),
            merged("#1", Err(SourceError("too large".to_owned()))),
        ])
    }
}

fn described(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    if change.body.is_empty() {
        vec![Found::author("no description".to_owned(), "write one")]
    } else {
        Vec::new()
    }
}

fn told_behind(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    vec![Found::author(
        format!("behind {:?}", change.proposed.behind),
        "catch up",
    )]
}

fn told_lines(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    vec![Found::author(
        format!("lines {:?}", change.lines),
        "read them",
    )]
}

fn body(change: &Change) -> String {
    change.body.clone()
}

#[derive(Debug)]
struct OnlyTheExplained;

impl Oracle for OnlyTheExplained {
    fn likelihood(&self, question: &Question) -> Result<Likelihood, OracleError> {
        let probability = if question.state == "explained" {
            0.9
        } else {
            0.1
        };
        Ok(Likelihood::from_probability(probability).unwrap())
    }
}

fn registry() -> Registry {
    Registry::with([Plugin {
        name: "sample",
        rules: vec![
            RuleDefinition {
                name: "behind",
                summary: "Says how far behind the head is.",
                options: &[],
                reads: &[Fact::Behind],
                judgment: Judgment::Facts(told_behind),
            },
            RuleDefinition {
                name: "lines",
                summary: "Says what lines the change adds.",
                options: &[],
                reads: &[Fact::Lines],
                judgment: Judgment::Facts(told_lines),
            },
            RuleDefinition {
                name: "loosening",
                summary: "Says what the change loosens.",
                options: &[],
                reads: &[Fact::Loosening],
                judgment: Judgment::Facts(described),
            },
            RuleDefinition {
                name: "described",
                summary: "The change is described.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(described),
            },
            RuleDefinition {
                name: "explained",
                summary: "The description explains.",
                options: &[],
                reads: &[],
                judgment: Judgment::Answer(Asked {
                    ask: "Does it explain?",
                    otherwise: "it does not explain",
                    action: None,
                    state: body,
                }),
            },
        ],
        presets: Vec::new(),
    }])
    .unwrap()
}

#[test]
fn each_merged_change_is_judged_by_the_rules_in_force_and_one_that_cannot_be_read_is_kept() {
    let history = History::new();
    let config = parse("[rules]\n\"sample/described\" = \"error\"\n").unwrap();
    let audited = audit(
        &history,
        &history,
        Askers::default(),
        3,
        &registry(),
        &config,
    )
    .unwrap()
    .audited;
    assert_eq!(history.asked.get(), 3);
    let outcomes: Vec<(&str, Option<bool>)> = audited
        .iter()
        .map(|one| {
            let blocked = one.outcome.as_ref().ok().map(|report| report.blocked());
            (one.reference.as_str(), blocked)
        })
        .collect();
    assert_eq!(
        outcomes,
        [("#3", Some(false)), ("#2", Some(true)), ("#1", None)]
    );
    assert_eq!(audited[1].title, "title of #2");
}

#[test]
fn a_file_naming_an_unknown_rule_is_refused_before_anything_is_listed() {
    let history = History::new();
    let config = parse("[rules]\n\"sample/missing\" = \"error\"\n").unwrap();
    assert!(matches!(
        audit(
            &history,
            &history,
            Askers::default(),
            3,
            &registry(),
            &config
        )
        .unwrap_err(),
        JudgeError::Rules(_)
    ));
    assert_eq!(history.asked.get(), 0);
}

#[test]
fn an_oracle_answers_for_every_merged_change_when_there_is_one() {
    let history = History::new();
    let config = parse("[rules]\n\"sample/explained\" = \"error\"\n").unwrap();
    let audited = audit(
        &history,
        &history,
        Askers {
            oracle: Some(&OnlyTheExplained),
            commands: None,
            process: None,
        },
        3,
        &registry(),
        &config,
    )
    .unwrap()
    .audited;
    let blocked: Vec<Option<bool>> = audited
        .iter()
        .map(|one| one.outcome.as_ref().ok().map(|report| report.blocked()))
        .collect();
    assert_eq!(blocked, [Some(false), Some(true), None]);
}

#[derive(Debug)]
struct Counts(Cell<usize>, RefCell<Vec<Option<Sha>>>);

impl mergelint_ports::RuleCommand for Counts {
    fn judge(
        &self,
        _: &mergelint_model::RuleId,
        _: &str,
        brief: &mergelint_model::Brief<'_>,
    ) -> Result<Vec<Found>, String> {
        self.0.set(self.0.get() + 1);
        self.1.borrow_mut().push(brief.onto.cloned());
        Ok(vec![Found::author(
            "it does not compile merged".to_owned(),
            "fix it",
        )])
    }
}

#[test]
fn audit_runs_the_commands_rules_name_for_each_change_it_can_read_and_names_no_branch_tip_to_them()
{
    let config =
        parse("[rule.\"team/merged\"]\nsummary = \"It compiles merged.\"\nrun = \"judge\"\n")
            .unwrap();
    let history = History::new();
    let counts = Counts(Cell::new(0), RefCell::new(Vec::new()));
    let audited = audit(
        &history,
        &history,
        Askers {
            oracle: None,
            commands: Some(&counts),
            process: None,
        },
        3,
        &registry(),
        &config,
    )
    .unwrap()
    .audited;
    assert_eq!(counts.0.get(), 2);
    assert_eq!(*counts.1.borrow(), [None, None]);
    let judged: Vec<bool> = audited
        .iter()
        .map(|one| {
            one.outcome.as_ref().is_ok_and(|report| {
                report
                    .findings
                    .iter()
                    .any(|finding| finding.message == "it does not compile merged")
            })
        })
        .collect();
    assert_eq!(judged, [true, true, false]);
}

#[test]
fn a_merged_change_is_not_asked_how_far_behind_it_was_and_is_asked_its_lines_while_a_rule_reads_them()
 {
    let history = History::new();
    let config =
        parse("[rules]\n\"sample/behind\" = \"error\"\n\"sample/lines\" = \"error\"\n").unwrap();
    let audited = audit(
        &history,
        &history,
        Askers::default(),
        3,
        &registry(),
        &config,
    )
    .unwrap()
    .audited;
    let said = |at: usize| -> Vec<String> {
        audited[at]
            .outcome
            .as_ref()
            .unwrap()
            .findings
            .iter()
            .map(|finding| finding.message.clone())
            .collect()
    };
    assert_eq!(said(0), ["behind None", "lines Some(Ok([]))"]);
    assert_eq!(
        said(1),
        [
            "behind None".to_owned(),
            format!(
                "lines {:?}",
                Some(Ok::<_, String>(vec![FileLines::left_out("huge.rs")]))
            )
        ]
    );
    assert_eq!(
        history.lines_asked.take(),
        ["#2"],
        "lines the forge gave with the change are kept, and one it could not read is not asked"
    );
    let unread = History::new();
    audit(
        &unread,
        &unread,
        Askers::default(),
        3,
        &registry(),
        &parse("[rules]\n\"sample/behind\" = \"error\"\n").unwrap(),
    )
    .unwrap();
    assert!(
        unread.lines_asked.take().is_empty(),
        "no rule reads them, so they are not asked"
    );
}

#[test]
fn audit_names_the_rules_on_that_it_cannot_judge_for_a_change_already_landed() {
    let history = History::new();
    let config = parse(
        "[rules]\n\"sample/lines\" = \"error\"\n\"sample/described\" = \"warn\"\n\"sample/loosening\" = \"warn\"\n\"sample/behind\" = \"error\"\n\n[rule.\"team/merged\"]\nsummary = \"It compiles merged.\"\nrun = \"judge\"\nat = \"land\"\n\n[rule.\"team/every\"]\nsummary = \"It compiles.\"\nrun = \"judge\"\n",
    )
    .unwrap();
    let unjudged: Vec<String> = audit(
        &history,
        &history,
        Askers::default(),
        3,
        &registry(),
        &config,
    )
    .unwrap()
    .unjudged
    .iter()
    .map(ToString::to_string)
    .collect();
    assert_eq!(
        unjudged,
        ["sample/behind", "sample/loosening", "team/merged"]
    );
    let none = parse("[rules]\n\"sample/lines\" = \"error\"\n").unwrap();
    assert!(
        audit(&history, &history, Askers::default(), 3, &registry(), &none)
            .unwrap()
            .unjudged
            .is_empty()
    );
}
