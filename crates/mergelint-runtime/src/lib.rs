mod check;

pub use check::{
    Bench, CheckError, Checked, Failed, Machine, Tried, check, rehearse, submit, verdict,
};

use mergelint_config::Config;
use mergelint_engine::{Registry, RegistryError, Report, evaluate};
use mergelint_model::{Answers, Level, Options};
use mergelint_ports::{ChangeSource, Oracle, SourceError};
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

pub fn judge(
    outside: Outside<'_>,
    reference: &str,
    registry: &Registry,
    config: &Config,
) -> Result<Report, JudgeError> {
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
    let ruleset = registry
        .ruleset(&config.extends, &levels)
        .map_err(JudgeError::Rules)?;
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
