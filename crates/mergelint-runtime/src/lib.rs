mod check;

pub use check::{
    Bench, CheckError, Checked, Failed, Machine, Tried, check, rehearse, submit, verdict,
};

use mergelint_config::Config;
use mergelint_engine::{Registry, RegistryError, Report, Ruleset, evaluate};
use mergelint_model::{Answers, Level, Options};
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

fn ruleset(registry: &Registry, config: &Config) -> Result<Ruleset, JudgeError> {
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
        .map_err(JudgeError::Rules)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audited {
    pub reference: String,
    pub title: String,
    pub outcome: Result<Report, SourceError>,
}

pub fn audit(
    history: &dyn MergedSource,
    limit: usize,
    registry: &Registry,
    config: &Config,
) -> Result<Vec<Audited>, JudgeError> {
    let ruleset = ruleset(registry, config)?;
    let merged = history.merged(limit).map_err(JudgeError::Source)?;
    Ok(merged
        .into_iter()
        .map(|merged| Audited {
            reference: merged.reference,
            title: merged.title,
            outcome: merged
                .change
                .map(|change| evaluate(&change, &ruleset, &Answers::new())),
        })
        .collect())
}

pub fn judge(
    outside: Outside<'_>,
    reference: &str,
    registry: &Registry,
    config: &Config,
) -> Result<Report, JudgeError> {
    let ruleset = ruleset(registry, config)?;
    let change = outside
        .changes
        .change(reference)
        .map_err(JudgeError::Source)?;
    let mut answers = Answers::new();
    if let Some(oracle) = outside.oracle {
        for question in ruleset.questions(&change) {
            if let Ok(likelihood) = oracle.likelihood(&question) {
                answers.insert(question.rule, likelihood);
            }
        }
    }
    Ok(evaluate(&change, &ruleset, &answers))
}
