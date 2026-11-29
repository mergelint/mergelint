mod card;
mod check;
mod stats;

pub use check::{
    Bench, CheckError, Checked, Dock, Hold, How, Landing, Machine, Recorded, Run, Started, Told,
    Tried, check, land, rehearse, submit, verdict, verify_start,
};
pub use stats::{Rounds, Spans, Spread, Stats, stats};

use mergelint_config::Config;
use mergelint_engine::{
    Registry, RegistryError, Report, Ruleset, evaluate, evaluate_since, worth_building_on,
};
use mergelint_model::{Answers, Change, Delta, Level, Options};
use mergelint_ports::{ChangeSource, MergedSource, Oracle, SourceError};
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct Outside<'a> {
    pub changes: &'a dyn ChangeSource,
    pub oracle: Option<&'a dyn Oracle>,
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

pub(crate) fn asked(oracle: Option<&dyn Oracle>, ruleset: &Ruleset, change: &Change) -> Answers {
    let mut answers = Answers::new();
    if let Some(oracle) = oracle {
        for question in ruleset.questions(change) {
            let answer = oracle
                .likelihood(&question)
                .map_err(|error| error.to_string());
            answers.insert(question.rule, answer);
        }
    }
    answers
}

pub fn audit(
    history: &dyn MergedSource,
    oracle: Option<&dyn Oracle>,
    limit: usize,
    registry: &Registry,
    config: &Config,
) -> Result<Vec<Audited>, JudgeError> {
    let ruleset = resolve(registry, config)?;
    let merged = history.merged(limit).map_err(JudgeError::Source)?;
    Ok(merged
        .into_iter()
        .map(|merged| Audited {
            reference: merged.reference,
            title: merged.title,
            commits: merged
                .change
                .as_ref()
                .ok()
                .and_then(|change| change.span.as_ref())
                .map(|span| span.commits),
            outcome: merged
                .change
                .map(|change| evaluate(&change, &ruleset, &asked(oracle, &ruleset, &change))),
        })
        .collect())
}

pub fn judge(
    outside: Outside<'_>,
    reference: &str,
    registry: &Registry,
    config: &Config,
) -> Result<Report, JudgeError> {
    let ruleset = resolve(registry, config)?;
    let change = outside
        .changes
        .change(reference)
        .map_err(JudgeError::Source)?;
    let answers = asked(outside.oracle, &ruleset, &change);
    let since = since_last_verdict(
        outside.changes,
        reference,
        &change,
        Some(&ruleset),
        config.builds_on_verdicts,
    )
    .map_err(JudgeError::Source)?;
    Ok(evaluate_since(&change, since.as_ref(), &ruleset, &answers))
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
