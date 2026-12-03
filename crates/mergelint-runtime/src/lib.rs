mod card;

pub use card::spent;
mod check;
mod landing;
mod loosening;
mod stats;
mod update;
mod verdict;

pub use check::{Bench, CheckError, Checked, Checking, Machine, Run, Told, Tried, check, rehearse};
pub use landing::{Dock, Landing, Order, Readying, Wording, land, ready};
pub use loosening::loosened;
pub use stats::{
    Amount, Budgeted, CheckCost, Rounds, Spans, Spread, Stats, UNPROVEN_AFTER, Unsplit, budgeted,
    compared, stats,
};
pub use update::{UpdateError, Updated, update};
pub use verdict::{Hold, How, Recorded, Started, submit, verdict, verify_start};

use mergelint_config::Config;
use mergelint_engine::{
    Fact, Registry, RegistryError, Report, Ruleset, evaluate, evaluate_since, worth_building_on,
};
use mergelint_model::{
    Answer, Answers, Change, Delta, Evidence, Level, Options, Question, RuleId, Runs, Sha, State,
    Wanted,
};
use mergelint_ports::{ChangeSource, MergedSource, Oracle, RuleCommand, RulesSource, SourceError};
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct Outside<'a> {
    pub changes: &'a dyn ChangeSource,
    pub askers: Askers<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JudgeError {
    Rules(RegistryError),
    Source(SourceError),
}

impl fmt::Display for JudgeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rules(error) => error.fmt(formatter),
            Self::Source(error) => error.fmt(formatter),
        }
    }
}

impl Error for JudgeError {}

pub fn resolve(registry: &Registry, config: &Config) -> Result<Ruleset, JudgeError> {
    let mut registry = registry.clone();
    let mut levels = Vec::new();
    for declared in &config.declared {
        registry.declare(declared).map_err(JudgeError::Rules)?;
        levels.push(Level {
            rule: declared.id.clone(),
            severity: declared.severity,
            options: Options::new(),
        });
    }
    levels.extend(config.levels.iter().cloned());
    registry
        .ruleset(&config.extends, &levels)
        .map(|ruleset| {
            ruleset
                .verified_at(config.verify.clone())
                .protecting(config.protect.clone())
                .checked_by(
                    config
                        .checks
                        .iter()
                        .map(|check| (check.name.clone(), check.when.clone()))
                        .collect(),
                )
                .building_on_verdicts(config.builds_on_verdicts)
                .carrying(config.carries)
        })
        .map_err(JudgeError::Rules)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audited {
    pub reference: String,
    pub title: String,
    pub commits: Option<u64>,
    pub outcome: Result<Report, SourceError>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audit {
    pub audited: Vec<Audited>,
    pub unjudged: Vec<RuleId>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Askers<'a> {
    pub oracle: Option<&'a dyn Oracle>,
    pub commands: Option<&'a dyn RuleCommand>,
    pub process: Option<Process<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct Process<'a> {
    pub registry: &'a Registry,
    pub before: Option<&'a Config>,
    pub source: &'a dyn RulesSource,
}

pub(crate) fn proposed(changes: &dyn ChangeSource, reference: &str) -> Result<Change, SourceError> {
    let change = changes.change(reference)?;
    match change.proposed.state {
        State::Open => Ok(change),
        State::Merged => Err(SourceError(format!(
            "the change {reference} is merged already: nothing is left to judge, record or land"
        ))),
        State::Closed => Err(SourceError(format!(
            "the change {reference} is closed: reopen it to judge, record or land it"
        ))),
    }
}

pub(crate) fn collected(
    askers: Askers<'_>,
    changes: &dyn ChangeSource,
    reference: &str,
    ruleset: &Ruleset,
    change: &Change,
) -> Change {
    let mut collected = guarded(askers, ruleset, change);
    if collected.proposed.behind.is_none() && ruleset.reads(Fact::Behind, change) {
        collected.proposed.behind = Some(
            changes
                .behind(reference, change)
                .map_err(|error| error.to_string()),
        );
    }
    if collected.lines.is_none() && ruleset.reads(Fact::Lines, change) {
        collected.lines = Some(
            changes
                .lines(reference, change)
                .map_err(|error| error.to_string()),
        );
    }
    collected
}

fn guarded(askers: Askers<'_>, ruleset: &Ruleset, change: &Change) -> Change {
    let mut guarded = change.clone();
    let Some(process) = askers.process else {
        return guarded;
    };
    if !ruleset.reads(Fact::Loosening, change) {
        return guarded;
    }
    if !change
        .paths
        .iter()
        .any(|path| path == mergelint_config::PROCESS)
    {
        return guarded;
    }
    guarded.loosens = match process.source.rules_at(&change.head) {
        Ok(Some(text)) => match mergelint_config::parse(&text) {
            Ok(after) => loosening::loosened(process.registry, process.before, Some(&after)),
            Err(error) => vec![format!("its mergelint.toml cannot be read: {error}")],
        },
        Ok(None) => loosening::loosened(process.registry, process.before, None),
        Err(error) => vec![format!(
            "its mergelint.toml could not be read, so whether it loosens the rules is not known: {error}"
        )],
    };
    guarded
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Judging,
    Landing,
}

pub(crate) fn asked(
    askers: Askers<'_>,
    ruleset: &Ruleset,
    change: &Change,
    stage: Stage,
) -> Answers {
    let mut answers = Answers::new();
    if let Some(oracle) = askers.oracle {
        for question in ruleset.questions(change) {
            answers.insert(question.rule.clone(), answered(oracle, &question));
        }
    }
    commanded(askers, ruleset, change, stage, &mut answers);
    answers
}

pub(crate) fn commanded(
    askers: Askers<'_>,
    ruleset: &Ruleset,
    change: &Change,
    stage: Stage,
    answers: &mut Answers,
) {
    for (rule, command, runs) in ruleset.commands(change) {
        if runs == Runs::AtLanding && stage == Stage::Judging {
            answers.insert(rule, Ok(Answer::LeftForLanding));
        } else if let Some(commands) = askers.commands {
            let found = commands
                .judge(&rule, &command, &change.brief())
                .map(Answer::Found);
            answers.insert(rule, found);
        }
    }
}

fn answered(oracle: &dyn Oracle, question: &Question) -> Result<Answer, String> {
    oracle
        .likelihood(question)
        .map(Answer::Likelihood)
        .map_err(|error| error.to_string())
}

pub(crate) fn reasked(
    askers: Askers<'_>,
    ruleset: &Ruleset,
    earlier: &Change,
    change: &Change,
    mut answers: Answers,
) -> Answers {
    if let Some(oracle) = askers.oracle {
        let asked_before = ruleset.questions(earlier);
        for question in ruleset.questions(change) {
            if !asked_before.contains(&question) {
                answers.insert(question.rule.clone(), answered(oracle, &question));
            }
        }
    }
    answers
}

pub(crate) fn evaluated(
    changes: &dyn ChangeSource,
    reference: &str,
    ruleset: &Ruleset,
    change: &Change,
    answers: &Answers,
) -> Result<(Report, Option<Delta>), SourceError> {
    let since = since_last_verdict(
        changes,
        reference,
        change,
        Some(ruleset),
        ruleset.builds_on_verdicts(),
    )?;
    Ok((
        evaluate_since(change, since.as_ref(), ruleset, answers),
        since,
    ))
}

pub fn audit(
    history: &dyn MergedSource,
    changes: &dyn ChangeSource,
    askers: Askers<'_>,
    limit: usize,
    registry: &Registry,
    config: &Config,
) -> Result<Audit, JudgeError> {
    let ruleset = resolve(registry, config)?;
    let merged = history.merged(limit).map_err(JudgeError::Source)?;
    let mut unjudged: Vec<RuleId> = [Fact::Behind, Fact::Loosening]
        .into_iter()
        .flat_map(|fact| ruleset.reading(fact))
        .chain(ruleset.left_for_landing())
        .collect();
    unjudged.sort();
    unjudged.dedup();
    let audited = merged
        .into_iter()
        .map(|merged| {
            let commits = merged
                .change
                .as_ref()
                .ok()
                .and_then(|change| change.span.as_ref())
                .map(|span| span.commits);
            let outcome = merged.change.map(|change| {
                let landed = landed(changes, &merged.reference, &ruleset, change);
                evaluate(
                    &landed,
                    &ruleset,
                    &asked(askers, &ruleset, &landed, Stage::Judging),
                )
            });
            Audited {
                reference: merged.reference,
                title: merged.title,
                commits,
                outcome,
            }
        })
        .collect();
    Ok(Audit { audited, unjudged })
}

fn landed(
    changes: &dyn ChangeSource,
    reference: &str,
    ruleset: &Ruleset,
    mut change: Change,
) -> Change {
    change.proposed.state = State::Merged;
    change.proposed.behind = None;
    change.proposed.onto = None;
    if change.lines.is_none() && ruleset.reads(Fact::Lines, &change) {
        change.lines = Some(
            changes
                .lines(reference, &change)
                .map_err(|error| error.to_string()),
        );
    }
    change
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub report: Report,
    pub evidence: Evidence,
    pub wanted: Wanted,
    pub onto: Option<Sha>,
}

pub fn judge(
    outside: Outside<'_>,
    reference: &str,
    registry: &Registry,
    config: &Config,
) -> Result<Judged, JudgeError> {
    judged(outside, reference, registry, config, Stage::Judging)
}

pub fn judge_as_landing(
    outside: Outside<'_>,
    reference: &str,
    registry: &Registry,
    config: &Config,
) -> Result<Judged, JudgeError> {
    judged(outside, reference, registry, config, Stage::Landing)
}

fn judged(
    outside: Outside<'_>,
    reference: &str,
    registry: &Registry,
    config: &Config,
    stage: Stage,
) -> Result<Judged, JudgeError> {
    let ruleset = resolve(registry, config)?;
    let change = proposed(outside.changes, reference).map_err(JudgeError::Source)?;
    let change = collected(
        outside.askers,
        outside.changes,
        reference,
        &ruleset,
        &change,
    );
    if stage == Stage::Landing {
        landing::onto_while_commanded(&ruleset, &change)
            .map_err(|error| JudgeError::Source(SourceError(error.to_string())))?;
    }
    let answers = asked(outside.askers, &ruleset, &change, stage);
    let (report, since) = evaluated(outside.changes, reference, &ruleset, &change, &answers)
        .map_err(JudgeError::Source)?;
    Ok(Judged {
        report,
        evidence: change.evidence(config.carries),
        wanted: ruleset.wanted(&change, since.as_ref()),
        onto: change.proposed.onto,
    })
}

pub(crate) fn since_last_verdict(
    changes: &dyn ChangeSource,
    reference: &str,
    change: &Change,
    rules: Option<&Ruleset>,
    builds_on_verdicts: bool,
) -> Result<Option<Delta>, SourceError> {
    let Some(earlier) = change.last_verified().filter(|_| builds_on_verdicts) else {
        return Ok(None);
    };
    Ok(changes
        .since(reference, change, earlier)?
        .filter(|delta| rules.is_none_or(|rules| worth_building_on(change, delta, rules))))
}
