use crate::card::{self, Card};
use mergelint_config::Config;
use mergelint_engine::{Next, Ruleset, evaluate, next};
use mergelint_model::{Answers, Change, Record, RecordKind, Sha, Verdict, is_agent_name};
use mergelint_ports::{
    ChangeSource, Checkout, LocalError, PassCache, RecordWriter, Runner, SourceError,
};
use std::collections::BTreeMap;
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
    pub rules: &'a Ruleset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub name: String,
    pub run: String,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tried {
    pub passed: Vec<String>,
    pub failed: Vec<Failed>,
    pub reused: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub head: Sha,
    pub tried: Tried,
    pub standing: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub head: Sha,
    pub standing: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    NoChecks,
    Dirty(Sha),
    NotAtHead { head: Sha, checkout: Sha },
    InvalidName(String),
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
                "this checkout has changes that are not in {checkout}; commit or stash them, because a record names a commit and must be about exactly its files"
            ),
            Self::NotAtHead { head, checkout } => write!(
                formatter,
                "the change's head is {head} and this checkout is at {checkout}; push, or check out that commit"
            ),
            Self::InvalidName(name) => write!(
                formatter,
                "--by takes a name of letters, digits, hyphens, underscores and dots, not \"{name}\""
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
            tried.passed.push(check.name.clone());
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
    author: Option<&str>,
) -> Result<Checked, CheckError> {
    if config.checks.is_empty() {
        return Err(CheckError::NoChecks);
    }
    let author = named(author)?;
    let checkout = at_head(bench, reference)?;
    let tried = rehearse(bench.machine, config, fresh)?;
    let kind = RecordKind::Checks {
        passed: tried.failed.is_empty(),
    };
    let mut lines = Vec::new();
    if author.is_some() {
        lines.push(Record::compose(
            &config.prefix,
            &RecordKind::Submitted,
            &checkout,
            author,
        ));
    }
    lines.push(Record::compose(&config.prefix, &kind, &checkout, None));
    let card = card::checks(&lines, &checkout, config, &tried, author);
    let standing = settle(bench, reference, &card)?;
    Ok(Checked {
        head: checkout,
        tried,
        standing,
    })
}

fn standing(rules: &Ruleset, change: &Change, reference: &str) -> String {
    match next(&evaluate(change, rules, &Answers::new())) {
        Next::Done => "it can merge.".to_owned(),
        Next::Wait { because } => format!("it cannot merge yet: {because}."),
        Next::Do { who, action, .. } => format!(
            "it cannot merge yet. Next, the {who}: {}.",
            action.replace("<change>", reference)
        ),
    }
}

fn outdated(change: &Change) -> Vec<String> {
    let mut at_head: BTreeMap<&str, bool> = BTreeMap::new();
    for record in &change.records {
        if let Some(comment) = &record.comment {
            *at_head.entry(comment).or_default() |= record.sha == change.head;
        }
    }
    at_head
        .into_iter()
        .filter(|(_, current)| !current)
        .map(|(comment, _)| comment.to_owned())
        .collect()
}

fn settle(bench: Bench<'_>, reference: &str, card: &Card) -> Result<Option<String>, CheckError> {
    let written = bench
        .records
        .write(reference, &card.text(None))
        .map_err(CheckError::Source)?;
    let Ok(after) = bench.changes.change(reference) else {
        return Ok(None);
    };
    let standing = standing(bench.rules, &after, reference);
    if let Some(written) = written {
        let _ = bench
            .records
            .amend(reference, &written, &card.text(Some(&standing)));
    }
    let outdated = outdated(&after);
    if !outdated.is_empty() {
        let _ = bench.records.retire(&outdated);
    }
    Ok(Some(standing))
}

fn at_head(bench: Bench<'_>, reference: &str) -> Result<Sha, CheckError> {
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
    Ok(checkout)
}

fn named(by: Option<&str>) -> Result<Option<&str>, CheckError> {
    match by {
        Some(name) if !is_agent_name(name) => Err(CheckError::InvalidName(name.to_owned())),
        by => Ok(by),
    }
}

pub fn verdict(
    bench: Bench<'_>,
    reference: &str,
    verdict: Verdict,
    by: Option<&str>,
    config: &Config,
) -> Result<Recorded, CheckError> {
    let by = named(by)?;
    let head = at_head(bench, reference)?;
    let line = Record::compose(&config.prefix, &RecordKind::Verdict(verdict), &head, by);
    let standing = settle(bench, reference, &card::verdict(line, &head, verdict, by))?;
    Ok(Recorded { head, standing })
}

pub fn submit(
    bench: Bench<'_>,
    reference: &str,
    by: &str,
    config: &Config,
) -> Result<Recorded, CheckError> {
    let by = named(Some(by))?;
    let head = bench
        .changes
        .change(reference)
        .map_err(CheckError::Source)?
        .head;
    let line = Record::compose(&config.prefix, &RecordKind::Submitted, &head, by);
    let card = card::submitted(line, &head, by.unwrap_or_default());
    let standing = settle(bench, reference, &card)?;
    Ok(Recorded { head, standing })
}
