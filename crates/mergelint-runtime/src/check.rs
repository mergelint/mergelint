use crate::Askers;
use crate::card::{self, Card};
use mergelint_config::{CheckCommand, Config, Reuse};
use mergelint_engine::{Next, Report, Ruleset, evaluate_since, next, touches};
use mergelint_model::{
    Actor, Change, REPLACED_AT_MOST, Record, RecordKind, Scope, Severity, Sha, is_agent_name,
};
use mergelint_ports::{
    ChangeSource, Checkout, LocalError, PassCache, RecordWriter, Runner, SourceError, Unreplayed,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

pub(crate) const NOTES: usize = 60_000;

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
    pub rules: Option<&'a Ruleset>,
    pub askers: Askers<'a>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub name: String,
    pub run: String,
    pub output: String,
    pub took: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tried {
    pub passed: Vec<Run>,
    pub failed: Vec<Run>,
    pub reused: Vec<String>,
    pub reused_by_paths: Vec<String>,
    pub skipped: Vec<String>,
    pub unscoped: bool,
    pub unremembered: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub head: Sha,
    pub tried: Tried,
    pub standing: Result<String, String>,
    pub replaced: Option<Result<Sha, (Sha, String)>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checking {
    Recorded(Box<Checked>),
    NothingToRun(Vec<String>),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Told<'a> {
    pub author: Option<&'a str>,
    pub replaces: Option<&'a Sha>,
    pub only: Option<&'a [String]>,
    pub outside: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    NoChecks,
    UnknownCheck(String),
    Dirty(Sha),
    NotAtHead { head: Sha, checkout: Sha },
    NotTheHeadVerified { head: Sha, verified: Sha },
    NotTheHeadJudged { head: Sha, judged: Sha },
    MovedWhileJudged { judged: Sha, head: Sha },
    NotTheBranchJudged { branch: String, at: Sha, named: Sha },
    BranchUnknownToCompare { branch: String },
    BranchUnknown { branch: String },
    BranchMovedWhileJudged { branch: String, was: Sha, is: Sha },
    BranchUnknownWhileJudged { branch: String },
    ChangedWhileJudged { changed: Vec<&'static str> },
    InvalidName(String),
    NotesTooLong(usize),
    MessageWithRebase,
    MessageCommand(String),
    FromOutside(Actor),
    Source(SourceError),
    Local(LocalError),
}

impl fmt::Display for CheckError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoChecks => formatter.write_str(
                "mergelint.toml declares no checks; add [checks.<name>] with a command to run",
            ),
            Self::UnknownCheck(name) => {
                write!(formatter, "mergelint.toml declares no check named {name}")
            }
            Self::Dirty(checkout) => write!(
                formatter,
                "this checkout has changes that are not in {checkout}; commit or stash them, because a record names a commit and must be about exactly its files"
            ),
            Self::NotAtHead { head, checkout } => write!(
                formatter,
                "the change's head is {head} and this checkout is at {checkout}; push, or check out that commit"
            ),
            Self::NotTheHeadVerified { head, verified } => write!(
                formatter,
                "the change's head is {head}, not {verified}; a verdict is about the commit that was verified, so verify {head}"
            ),
            Self::NotTheHeadJudged { head, judged } => write!(
                formatter,
                "the change's head is {head}, not {judged}, which --head names; nothing was landed, since the head that was checked and verified is not the one that would land"
            ),
            Self::MovedWhileJudged { judged, head } => write!(
                formatter,
                "the change's head moved from {judged} to {head} while the rules' commands ran; nothing was landed, so check and verify {head}, then land it"
            ),
            Self::NotTheBranchJudged { branch, at, named } => write!(
                formatter,
                "{branch} is at {at}, not {named}, which --onto names; nothing was landed, since the change was checked onto another commit than the one it would land on"
            ),
            Self::BranchUnknownToCompare { branch } => write!(
                formatter,
                "the forge does not say which commit {branch} is at, so whether it is the one --onto names cannot be told; nothing was landed"
            ),
            Self::BranchUnknown { branch } => write!(
                formatter,
                "the forge does not say which commit {branch} is at, so whether it moves while the rules' commands run could not be told; nothing was run or landed, so have the forge say it, as GitHub does and a `[forge] command` does with \"onto\", then run land again"
            ),
            Self::BranchMovedWhileJudged { branch, was, is } => write!(
                formatter,
                "{branch} moved from {was} to {is} while the rules' commands ran, so what they judged is not what would land; nothing was landed, so run land again"
            ),
            Self::BranchUnknownWhileJudged { branch } => write!(
                formatter,
                "which commit {branch} is at could not be read again once the rules' commands ran, so whether it moved meanwhile is not known; nothing was landed, so run land again"
            ),
            Self::ChangedWhileJudged { changed } => write!(
                formatter,
                "what the rules' commands read changed while they ran, and changed again while they ran once more on what it had become ({}); nothing was landed, so run land again once the change holds still",
                changed.join(", ")
            ),
            Self::InvalidName(name) => write!(
                formatter,
                "--by takes a name of letters, digits, hyphens, underscores and dots, not \"{name}\""
            ),
            Self::NotesTooLong(length) => write!(
                formatter,
                "the notes are {length} characters; a comment holds {NOTES} at most, so put the rest somewhere it can be linked to"
            ),
            Self::MessageWithRebase => formatter.write_str(
                "[land] method is rebase, which lands the change's commits as they are, so it takes no message",
            ),
            Self::MessageCommand(reason) => write!(
                formatter,
                "the message command gave no message to land with: {reason}; nothing was landed"
            ),
            Self::FromOutside(opener) => write!(
                formatter,
                "{opener}, who opened this pull request, may not write to this repository, and its checks would run the commands it brings with whatever this machine holds, its tokens and keys among them; whether to run them, here or somewhere that holds nothing, is a person's decision, and `--outside` runs them once a person has made it"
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
    let touched = machine.checkout.touched().map_err(CheckError::Local)?;
    let Some(touched) = touched else {
        let mut tried = run_checks(machine, config.checks.iter().collect(), Vec::new(), fresh)?;
        tried.unscoped = config.checks.iter().any(|check| !check.when.is_empty());
        return Ok(tried);
    };
    let (concerned, unconcerned): (Vec<&CheckCommand>, Vec<&CheckCommand>) = config
        .checks
        .iter()
        .partition(|check| touches(&check.when, &touched));
    let skipped = unconcerned.iter().map(|check| check.name.clone()).collect();
    run_checks(machine, concerned, skipped, fresh)
}

fn run_checks(
    machine: Machine<'_>,
    checks: Vec<&CheckCommand>,
    skipped: Vec<String>,
    fresh: bool,
) -> Result<Tried, CheckError> {
    let mut tried = Tried {
        skipped,
        ..Tried::default()
    };
    let tree = match machine.checkout.tree() {
        Ok(tree) => Some(tree),
        Err(why) => {
            tried.unremembered = Some(why.0);
            None
        }
    };
    for check in checks {
        let under_its_paths = match (check.reuse, tree.as_deref()) {
            (Reuse::SamePaths, Some(tree)) => machine
                .checkout
                .tree_under(tree, &|path| touches(&check.when, &[path.to_owned()]))
                .ok(),
            _ => None,
        };
        let key = under_its_paths.as_deref().or(tree.as_deref());
        let _turn = key
            .filter(|_| !fresh)
            .map(|key| machine.cache.turn(key, &check.name));
        let known = key.filter(|key| !fresh && machine.cache.passed(key, &check.name, &check.run));
        if known.is_some() {
            match under_its_paths {
                Some(_) => tried.reused_by_paths.push(check.name.clone()),
                None => tried.reused.push(check.name.clone()),
            }
            continue;
        }
        let ran = machine.runner.run(&check.run).map_err(CheckError::Local)?;
        let run = Run {
            name: check.name.clone(),
            run: check.run.clone(),
            output: ran.output,
            took: ran.took,
        };
        if ran.passed {
            tried.passed.push(run);
            if let Some(key) = key {
                machine.cache.remember(key, &check.name, &check.run);
            }
        } else {
            tried.failed.push(run);
        }
    }
    Ok(tried)
}

pub(crate) fn reach(
    bench: Bench<'_>,
    reference: &str,
    change: &Change,
    config: &Config,
) -> Option<Sha> {
    change
        .span
        .as_ref()
        .and_then(|span| span.base.clone())
        .or_else(|| {
            config
                .carries
                .then(|| bench.changes.base(reference, change))
                .flatten()
        })
}

fn verdict_to_carry(
    bench: Bench<'_>,
    before: &Change,
    earlier: &Sha,
) -> Result<(Sha, Sha), String> {
    let read_there = if before.records.iter().any(|record| record.sha == *earlier) {
        None
    } else {
        Some(
            bench
                .changes
                .change(earlier.as_str())
                .map_err(|error| format!("its records could not be read: {error}"))?,
        )
    };
    let mut at = earlier.clone();
    let mut followed = vec![before.head.clone()];
    while followed.len() <= REPLACED_AT_MOST + 1 {
        let verdict = before
            .verdict_at(&at)
            .or_else(|| read_there.as_ref().and_then(|there| there.verdict_at(&at)));
        if let Some(verdict) = verdict {
            return match &verdict.scope.since {
                Some(base_then) => Ok((at.clone(), base_then.clone())),
                None => Err(format!(
                    "the verdict at {at} does not say what the change was based on"
                )),
            };
        }
        let replaced = before
            .replaced_at(&at)
            .or_else(|| read_there.as_ref().and_then(|there| there.replaced_at(&at)))
            .cloned();
        match replaced {
            Some(next) if !followed.contains(&next) && next != at => {
                followed.push(at);
                at = next;
            }
            _ => break,
        }
    }
    Err("no verdict was recorded there, nor at a commit it replaces".to_owned())
}

fn replays(
    bench: Bench<'_>,
    before: &Change,
    onto: Option<&Sha>,
    earlier: &Sha,
) -> Result<Sha, String> {
    if *earlier == before.head {
        return Err("that is this head itself".to_owned());
    }
    let onto = onto.ok_or("the forge does not say what this change is based on")?;
    let (verified, base_then) = verdict_to_carry(bench, before, earlier)?;
    let replayed = bench
        .machine
        .checkout
        .replayed(&base_then, &verified, onto)
        .map_err(|unreplayed| match unreplayed {
            Unreplayed::Missing(commit) => {
                format!("{verified} could not be replayed here: {commit} is not in this checkout")
            }
            Unreplayed::Conflicts => format!("{verified} does not apply cleanly on {onto}"),
            Unreplayed::Failed(why) => format!("{verified} could not be replayed here: {why}"),
        })?;
    let committed = bench
        .machine
        .checkout
        .tree_at(&before.head)
        .map_err(|error| error.to_string())?;
    if replayed == committed {
        Ok(verified)
    } else {
        Err(format!(
            "{verified} replayed on {onto} does not give the files of this head"
        ))
    }
}

fn same_change(
    bench: Bench<'_>,
    before: &Change,
    onto: Option<&Sha>,
    named: Option<&Sha>,
) -> Option<Result<Sha, (Sha, String)>> {
    let earlier = match named {
        Some(earlier) => earlier.clone(),
        None => before
            .records
            .iter()
            .rev()
            .find(|record| {
                record.sha != before.head
                    && matches!(record.kind, RecordKind::Verdict(_))
                    && record.scope.since.is_some()
            })?
            .sha
            .clone(),
    };
    match replays(bench, before, onto, &earlier) {
        Ok(verified) => Some(Ok(verified)),
        Err(why) if named.is_some() => Some(Err((earlier, why))),
        Err(_) => None,
    }
}

pub fn check(
    bench: Bench<'_>,
    reference: &str,
    config: &Config,
    fresh: bool,
    told: Told<'_>,
) -> Result<Checking, CheckError> {
    if config.checks.is_empty() {
        return Err(CheckError::NoChecks);
    }
    let author = named(told.author)?;
    if let Some(unknown) = told
        .only
        .into_iter()
        .flatten()
        .find(|name| !config.checks.iter().any(|check| &&check.name == name))
    {
        return Err(CheckError::UnknownCheck(unknown.clone()));
    }
    let before = at_head(bench, reference)?;
    if before.proposed.from_outside && !told.outside {
        return Err(CheckError::FromOutside(before.author));
    }
    let checkout = before.head.clone();
    let (concerned, unconcerned): (Vec<&CheckCommand>, Vec<&CheckCommand>) = config
        .checks
        .iter()
        .filter(|check| told.only.is_none_or(|only| only.contains(&check.name)))
        .partition(|check| touches(&check.when, &before.paths));
    if let (Some(only), true) = (told.only, concerned.is_empty()) {
        return Ok(Checking::NothingToRun(only.to_vec()));
    }
    let skipped = unconcerned.iter().map(|check| check.name.clone()).collect();
    let tried = run_checks(bench.machine, concerned, skipped, fresh)?;
    let kind = RecordKind::Checks {
        passed: tried.failed.is_empty(),
    };
    let since = reach(bench, reference, &before, config);
    let replaced = if told.only.is_none() && (config.carries || told.replaces.is_some()) {
        same_change(bench, &before, since.as_ref(), told.replaces)
    } else {
        None
    };
    let scope = Scope {
        since,
        replaces: replaced
            .as_ref()
            .and_then(|replaced| replaced.as_ref().ok().cloned()),
        ..Scope::default()
    };
    let mut lines = Vec::new();
    if author.is_some() {
        lines.push(Record::compose(
            &config.prefix,
            &RecordKind::Submitted,
            &checkout,
            author,
            &Scope::default(),
        ));
    }
    let ran: Vec<&Run> = tried.passed.iter().chain(&tried.failed).collect();
    let mut each: Vec<(String, Option<u64>)> = ran
        .iter()
        .map(|run| (run.name.clone(), Some(run.took)))
        .chain(
            tried
                .reused
                .iter()
                .chain(&tried.reused_by_paths)
                .map(|name| (name.clone(), None)),
        )
        .collect();
    each.sort_by_key(|(name, _)| config.checks.iter().position(|check| &check.name == name));
    for (name, took) in each {
        let passed = !tried.failed.iter().any(|run| run.name == name);
        lines.push(Record::compose(
            &config.prefix,
            &RecordKind::Checks { passed },
            &checkout,
            None,
            &Scope {
                since: scope.since.clone(),
                check: Some(name),
                took,
                ..Scope::default()
            },
        ));
    }
    if told.only.is_none() {
        let took = (!ran.is_empty()).then(|| ran.iter().map(|run| run.took).sum());
        lines.push(Record::compose(
            &config.prefix,
            &kind,
            &checkout,
            None,
            &Scope {
                took,
                ..scope.clone()
            },
        ));
    }
    let card = card::checks(
        &lines,
        &checkout,
        config,
        &tried,
        author,
        before.span.as_ref(),
        scope.replaces.as_ref(),
    );
    let standing = settle(bench, reference, &card, &before)?;
    Ok(Checking::Recorded(Box::new(Checked {
        head: checkout,
        tried,
        standing,
        replaced,
    })))
}

fn plain(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(200).collect()
}

fn standing(report: &Report, reference: &str) -> String {
    let warnings = report
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Warn)
        .count();
    let noted = match warnings {
        0 => String::new(),
        1 => format!(" `mergelint can-merge {reference}` shows 1 warning."),
        more => format!(" `mergelint can-merge {reference}` shows {more} warnings."),
    };
    match next(report) {
        Next::Done => format!("it can merge.{noted}"),
        Next::Wait { because } => format!("it cannot merge yet: {}.{noted}", plain(&because)),
        Next::Do {
            held_by: Some(holder),
            ..
        } => format!("it cannot merge yet. `{holder}` has started verifying the head.{noted}"),
        Next::Do { who, action, .. } => format!(
            "it cannot merge yet. Next, the {who}: {}.{noted}",
            action.replace("<change>", reference)
        ),
    }
}

fn outdated(change: &Change) -> Vec<String> {
    let names_author = change
        .records
        .iter()
        .rev()
        .find(|record| record.kind == RecordKind::Submitted)
        .and_then(|record| record.comment.as_deref());
    let mut at_head: BTreeMap<&str, bool> = BTreeMap::new();
    for record in &change.records {
        if let Some(comment) = &record.comment {
            *at_head.entry(comment).or_default() |= record.sha == change.head;
        }
    }
    at_head
        .into_iter()
        .filter(|(comment, current)| !current && Some(*comment) != names_author)
        .map(|(comment, _)| comment.to_owned())
        .collect()
}

pub(crate) fn settle(
    bench: Bench<'_>,
    reference: &str,
    card: &Card,
    before: &Change,
) -> Result<Result<String, String>, CheckError> {
    seen_again(bench, reference, card, before).map(|(standing, _)| standing)
}

pub(crate) fn seen_again(
    bench: Bench<'_>,
    reference: &str,
    card: &Card,
    before: &Change,
) -> Result<(Result<String, String>, Option<Change>), CheckError> {
    let written = bench
        .records
        .write(reference, &card.text(None))
        .map_err(CheckError::Source)?;
    let seen = |change: &Change| change.records.len() + change.rejected.len();
    let after = match bench.changes.change(reference) {
        Ok(after) if seen(&after) > seen(before) => after,
        Ok(_) => {
            return Ok((
                Err("the forge does not show the new record yet".to_owned()),
                None,
            ));
        }
        Err(error) => {
            return Ok((
                Err(format!("the change could not be read again: {error}")),
                None,
            ));
        }
    };
    let Some(rules) = bench.rules else {
        return Ok((
            Err("the rules in mergelint.toml could not be resolved".to_owned()),
            Some(after),
        ));
    };
    let after = crate::collected(bench.askers, bench.changes, reference, rules, &after);
    let answers = crate::asked(bench.askers, rules, &after, crate::Stage::Judging);
    let since = match crate::since_last_verdict(
        bench.changes,
        reference,
        &after,
        Some(rules),
        rules.builds_on_verdicts(),
    ) {
        Ok(since) => since,
        Err(error) => {
            return Ok((
                Err(format!(
                    "what changed since the last verdict could not be read: {error}"
                )),
                Some(after),
            ));
        }
    };
    let standing = standing(
        &evaluate_since(&after, since.as_ref(), rules, &answers),
        reference,
    );
    if let Some(written) = written {
        let _ = bench
            .records
            .amend(reference, &written, &card.text(Some(&standing)));
    }
    let outdated = outdated(&rules.as_judged(&after));
    if !outdated.is_empty() {
        let _ = bench.records.retire(&outdated);
    }
    Ok((Ok(standing), Some(after)))
}

pub(crate) fn at_head(bench: Bench<'_>, reference: &str) -> Result<Change, CheckError> {
    let checkout = bench.machine.checkout.head().map_err(CheckError::Local)?;
    if !bench.machine.checkout.clean().map_err(CheckError::Local)? {
        return Err(CheckError::Dirty(checkout));
    }
    let change = crate::proposed(bench.changes, reference).map_err(CheckError::Source)?;
    if change.head != checkout {
        return Err(CheckError::NotAtHead {
            head: change.head,
            checkout,
        });
    }
    Ok(change)
}

pub(crate) fn verified_head(
    bench: Bench<'_>,
    reference: &str,
    verified: &Sha,
) -> Result<Change, CheckError> {
    let change = crate::proposed(bench.changes, reference).map_err(CheckError::Source)?;
    if &change.head != verified {
        return Err(CheckError::NotTheHeadVerified {
            head: change.head,
            verified: verified.clone(),
        });
    }
    Ok(change)
}

pub(crate) fn named(by: Option<&str>) -> Result<Option<&str>, CheckError> {
    match by {
        Some(name) if !is_agent_name(name) => Err(CheckError::InvalidName(name.to_owned())),
        by => Ok(by),
    }
}
