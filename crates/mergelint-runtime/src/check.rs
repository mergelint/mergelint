use mergelint_config::Config;
use mergelint_model::{Record, RecordKind, Sha};
use mergelint_ports::{
    ChangeSource, Checkout, LocalError, PassCache, RecordWriter, Runner, SourceError,
};
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct Machine<'a> {
    pub checkout: &'a dyn Checkout,
    pub runner: &'a dyn Runner,
    pub cache: &'a dyn PassCache,
}

#[derive(Debug, Clone, Copy)]
pub struct Bench<'a> {
    pub changes: &'a dyn ChangeSource,
    pub records: &'a dyn RecordWriter,
    pub machine: Machine<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub name: String,
    pub run: String,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tried {
    pub failed: Vec<Failed>,
    pub reused: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub head: Sha,
    pub tried: Tried,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    NoChecks,
    Dirty(Sha),
    NotAtHead { head: Sha, checkout: Sha },
    Source(SourceError),
    Local(LocalError),
}

impl fmt::Display for CheckError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoChecks => formatter.write_str(
                "mergelint.toml declares no checks; add [checks.<name>] with a command to run",
            ),
            Self::Dirty(checkout) => write!(
                formatter,
                "this checkout has changes that are not in {checkout}; commit or stash them, so the checks run on the commit the record names"
            ),
            Self::NotAtHead { head, checkout } => write!(
                formatter,
                "the pull request's head is {head} and this checkout is at {checkout}; push, or check out the head"
            ),
            Self::Source(error) => error.fmt(formatter),
            Self::Local(error) => error.fmt(formatter),
        }
    }
}

impl Error for CheckError {}

pub fn rehearse(machine: Machine<'_>, config: &Config, fresh: bool) -> Result<Tried, CheckError> {
    if config.checks.is_empty() {
        return Err(CheckError::NoChecks);
    }
    let tree = machine.checkout.tree().ok();
    let mut tried = Tried::default();
    for check in &config.checks {
        let known = tree
            .as_deref()
            .filter(|tree| !fresh && machine.cache.passed(tree, &check.name, &check.run));
        if known.is_some() {
            tried.reused.push(check.name.clone());
            continue;
        }
        let ran = machine.runner.run(&check.run).map_err(CheckError::Local)?;
        if ran.passed {
            if let Some(tree) = &tree {
                machine.cache.remember(tree, &check.name, &check.run);
            }
        } else {
            tried.failed.push(Failed {
                name: check.name.clone(),
                run: check.run.clone(),
                output: ran.output,
            });
        }
    }
    Ok(tried)
}

pub fn check(
    bench: Bench<'_>,
    reference: &str,
    config: &Config,
    fresh: bool,
) -> Result<Checked, CheckError> {
    if config.checks.is_empty() {
        return Err(CheckError::NoChecks);
    }
    let checkout = bench.machine.checkout.head().map_err(CheckError::Local)?;
    if !bench.machine.checkout.clean().map_err(CheckError::Local)? {
        return Err(CheckError::Dirty(checkout));
    }
    let change = bench
        .changes
        .change(reference)
        .map_err(CheckError::Source)?;
    if change.head != checkout {
        return Err(CheckError::NotAtHead {
            head: change.head,
            checkout,
        });
    }
    let tried = rehearse(bench.machine, config, fresh)?;
    let kind = RecordKind::Checks {
        passed: tried.failed.is_empty(),
    };
    let mut comment = Record::compose(&config.prefix, &kind, &checkout, None);
    if !tried.failed.is_empty() {
        let names: Vec<&str> = tried
            .failed
            .iter()
            .map(|check| check.name.as_str())
            .collect();
        comment.push_str(&format!("\n\nFailed: {}", names.join(", ")));
    }
    bench
        .records
        .write(reference, &comment)
        .map_err(CheckError::Source)?;
    Ok(Checked {
        head: checkout,
        tried,
    })
}
