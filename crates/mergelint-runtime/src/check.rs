use crate::Askers;
use crate::card::{self, Card};
use mergelint_config::{CheckCommand, Config, LandMessage, Reuse};
use mergelint_engine::{
    Next, Report, Ruleset, evaluate, evaluate_since, next, touches, wanted_since,
};
use mergelint_model::{
    Actor, Change, REPLACED_AT_MOST, Record, RecordKind, Role, Scope, Severity, Sha, Verdict,
    Wanted, is_agent_name,
};
use mergelint_ports::{
    ChangeSource, Checkout, Lander, LocalError, Merging, PassCache, RecordWriter, Runner,
    SourceError, Unreplayed,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

const NOTES: usize = 60_000;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub head: Sha,
    pub standing: Result<String, String>,
    pub after: Option<Sha>,
}

#[derive(Debug, Clone, Copy)]
pub struct Dock<'a> {
    pub changes: &'a dyn ChangeSource,
    pub records: &'a dyn RecordWriter,
    pub lander: &'a dyn Lander,
    pub askers: Askers<'a>,
    pub rules: &'a Ruleset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readying {
    NotDraft,
    Refused(Report),
    Marked(Sha),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landing {
    Refused(Report),
    Landed {
        head: Sha,
        landed_as: Sha,
        receipt: Result<(), String>,
        warned: Report,
    },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct How<'a> {
    pub notes: Option<&'a str>,
    pub whole: bool,
    pub head: Option<&'a Sha>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hold {
    Yours,
    Theirs(Actor),
    Void(String),
    Unconfirmed(String),
    NothingOwed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub head: Sha,
    pub hold: Hold,
    pub wanted: Wanted,
    pub standing: Option<Result<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    NoChecks,
    UnknownCheck(String),
    Dirty(Sha),
    NotAtHead { head: Sha, checkout: Sha },
    NotTheHeadVerified { head: Sha, verified: Sha },
    InvalidName(String),
    NotesTooLong(usize),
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
            Self::InvalidName(name) => write!(
                formatter,
                "--by takes a name of letters, digits, hyphens, underscores and dots, not \"{name}\""
            ),
            Self::NotesTooLong(length) => write!(
                formatter,
                "the notes are {length} characters; a comment holds {NOTES} at most, so put the rest somewhere it can be linked to"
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

fn reach(bench: Bench<'_>, reference: &str, change: &Change, config: &Config) -> Option<Sha> {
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
    match told.only {
        None => lines.push(Record::compose(
            &config.prefix,
            &kind,
            &checkout,
            None,
            &scope,
        )),
        Some(_) => {
            let ran = tried
                .passed
                .iter()
                .chain(&tried.failed)
                .map(|run| run.name.clone())
                .chain(tried.reused.iter().cloned())
                .chain(tried.reused_by_paths.iter().cloned());
            for name in ran {
                let passed = !tried.failed.iter().any(|run| run.name == name);
                lines.push(Record::compose(
                    &config.prefix,
                    &RecordKind::Checks { passed },
                    &checkout,
                    None,
                    &Scope {
                        since: scope.since.clone(),
                        check: Some(name),
                        ..Scope::default()
                    },
                ));
            }
        }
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

fn settle(
    bench: Bench<'_>,
    reference: &str,
    card: &Card,
    before: &Change,
) -> Result<Result<String, String>, CheckError> {
    seen_again(bench, reference, card, before).map(|(standing, _)| standing)
}

fn seen_again(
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

fn at_head(bench: Bench<'_>, reference: &str) -> Result<Change, CheckError> {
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
    Ok(change)
}

fn verified_head(bench: Bench<'_>, reference: &str, verified: &Sha) -> Result<Change, CheckError> {
    let change = bench
        .changes
        .change(reference)
        .map_err(CheckError::Source)?;
    if &change.head != verified {
        return Err(CheckError::NotTheHeadVerified {
            head: change.head,
            verified: verified.clone(),
        });
    }
    Ok(change)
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
    how: How<'_>,
    config: &Config,
) -> Result<Recorded, CheckError> {
    let How { notes, whole, head } = how;
    let by = named(by)?;
    let length = notes.map_or(0, |notes| notes.chars().count());
    if length > NOTES {
        return Err(CheckError::NotesTooLong(length));
    }
    let before = match head {
        Some(verified) => verified_head(bench, reference, verified)?,
        None => at_head(bench, reference)?,
    };
    let head = before.head.clone();
    let since = crate::since_last_verdict(
        bench.changes,
        reference,
        &before,
        bench.rules,
        config.builds_on_verdicts && !whole,
    )
    .map_err(CheckError::Source)?;
    let wanted = wanted_since(
        &config.verify,
        &before.paths,
        since.as_ref(),
        config.builds_on_verdicts,
    );
    let scope = Scope {
        since: reach(bench, reference, &before, config),
        depth: match &wanted.since {
            Some(since) => since.depth.clone(),
            None => wanted.depth.clone(),
        },
        after: wanted.since.as_ref().map(|since| since.after.clone()),
        ..Scope::default()
    };
    let line = Record::compose(
        &config.prefix,
        &RecordKind::Verdict(verdict),
        &head,
        by,
        &scope,
    );
    let given = card::Said {
        verdict,
        by,
        notes,
        wanted: &wanted,
    };
    let card = card::verdict(line, &head, &given, before.span.as_ref());
    let standing = settle(bench, reference, &card, &before)?;
    Ok(Recorded {
        head,
        standing,
        after: scope.after,
    })
}

pub fn submit(
    bench: Bench<'_>,
    reference: &str,
    by: &str,
    config: &Config,
) -> Result<Recorded, CheckError> {
    let by = named(Some(by))?;
    let before = bench
        .changes
        .change(reference)
        .map_err(CheckError::Source)?;
    let head = before.head.clone();
    let line = Record::compose(
        &config.prefix,
        &RecordKind::Submitted,
        &head,
        by,
        &Scope::default(),
    );
    let card = card::submitted(line, &head, by.unwrap_or_default());
    let standing = settle(bench, reference, &card, &before)?;
    Ok(Recorded {
        head,
        standing,
        after: None,
    })
}

pub fn verify_start(
    bench: Bench<'_>,
    reference: &str,
    by: &str,
    take_over: bool,
    config: &Config,
) -> Result<Started, CheckError> {
    named(Some(by))?;
    let me = Actor::Agent(by.to_owned());
    let before = bench
        .changes
        .change(reference)
        .map_err(CheckError::Source)?;
    let head = before.head.clone();
    let since = crate::since_last_verdict(
        bench.changes,
        reference,
        &before,
        bench.rules,
        config.builds_on_verdicts,
    )
    .map_err(CheckError::Source)?;
    let wanted = wanted_since(
        &config.verify,
        &before.paths,
        since.as_ref(),
        config.builds_on_verdicts,
    );
    let started = |hold: Hold, standing: Option<Result<String, String>>| Started {
        head: head.clone(),
        hold,
        wanted: wanted.clone(),
        standing,
    };
    let nothing_owed = bench.rules.is_some_and(|rules| {
        let answers = crate::asked(bench.askers, rules, &before, crate::Stage::Judging);
        next(&evaluate(&before, rules, &answers)) == Next::Done
    });
    if nothing_owed {
        return Ok(started(Hold::NothingOwed, None));
    }
    let from = match before.verifying() {
        Some(holder) if *holder == me => return Ok(started(Hold::Yours, None)),
        Some(holder) if !take_over => return Ok(started(Hold::Theirs(holder.clone()), None)),
        holder => holder.map(Actor::to_string),
    };
    let line = Record::compose(
        &config.prefix,
        &RecordKind::VerifyStarted { from: from.clone() },
        &head,
        Some(by),
        &Scope::default(),
    );
    let card = card::started(line, &head, by, from.as_deref(), &wanted);
    let (standing, after) = seen_again(bench, reference, &card, &before)?;
    let hold = match (&after, &standing) {
        (Some(after), _) => match after.verifying() {
            Some(holder) if *holder == me => Hold::Yours,
            Some(holder) => Hold::Theirs(holder.clone()),
            None if after.head != head => Hold::Void(format!(
                "the head moved to {} while it was being written",
                after.head
            )),
            None if after.rejected.len() > before.rejected.len() => Hold::Void(
                "it was written by an account whose records do not count here".to_owned(),
            ),
            None => Hold::Void("a verdict was recorded at the head meanwhile".to_owned()),
        },
        (None, Err(why)) => Hold::Unconfirmed(why.clone()),
        (None, Ok(_)) => Hold::Unconfirmed("the change could not be read again".to_owned()),
    };
    Ok(started(hold, Some(standing)))
}

pub fn ready(dock: Dock<'_>, reference: &str) -> Result<Readying, CheckError> {
    dock.lander.admits(reference).map_err(CheckError::Source)?;
    let change = dock.changes.change(reference).map_err(CheckError::Source)?;
    if !change.proposed.draft {
        return Ok(Readying::NotDraft);
    }
    let answers = crate::asked(dock.askers, dock.rules, &change, crate::Stage::Judging);
    let report = evaluate(&change, dock.rules, &answers);
    let owed = report.findings.iter().any(|finding| {
        finding.severity == Severity::Error && !finding.last && finding.owed_by != Role::Nobody
    });
    if owed {
        return Ok(Readying::Refused(report));
    }
    dock.lander
        .ready(reference, &change.head)
        .map_err(CheckError::Source)?;
    Ok(Readying::Marked(change.head))
}

fn landing_message(change: &Change, config: &Config) -> (Option<String>, Option<String>) {
    let evidence = change.evidence(config.carries);
    let trailers: Vec<String> = evidence
        .checks
        .iter()
        .chain(&evidence.verdict)
        .map(|record| {
            let by = record.by.to_string();
            format!(
                "Mergelint-Record: {}",
                Record::compose(
                    &config.prefix,
                    &record.kind,
                    &record.sha,
                    Some(&by),
                    &record.scope
                )
            )
        })
        .collect();
    let trailers = trailers.join("\n");
    let joined = |text: &str| match (text.trim(), trailers.is_empty()) {
        ("", true) => None,
        ("", false) => Some(trailers.clone()),
        (text, true) => Some(text.to_owned()),
        (text, false) if ends_in_trailers(text) => Some(format!("{text}\n{trailers}")),
        (text, false) => Some(format!("{text}\n\n{trailers}")),
    };
    match config.land_message {
        _ if config.land_method.as_deref() == Some("rebase") => (None, None),
        LandMessage::ForgeDefault => (None, None),
        LandMessage::Records => (None, joined("")),
        LandMessage::PullRequest => (Some(change.title.clone()), joined(&change.body)),
    }
}

fn ends_in_trailers(text: &str) -> bool {
    let last = text.rsplit("\n\n").next().unwrap_or_default();
    let is_trailer = |line: &str| {
        line.split_once(": ").is_some_and(|(token, value)| {
            !token.is_empty()
                && !value.trim().is_empty()
                && token
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
        })
    };
    let mut lines = last.lines();
    lines.next().is_some_and(is_trailer)
        && lines.all(|line| line.starts_with([' ', '\t']) || is_trailer(line))
}

pub fn land(
    dock: Dock<'_>,
    reference: &str,
    by: Option<&str>,
    config: &Config,
) -> Result<Landing, CheckError> {
    let by = named(by)?;
    dock.lander.admits(reference).map_err(CheckError::Source)?;
    let change = dock.changes.change(reference).map_err(CheckError::Source)?;
    let answers = crate::asked(dock.askers, dock.rules, &change, crate::Stage::Landing);
    let report = evaluate(&change, dock.rules, &answers);
    if report.blocked() {
        return Ok(Landing::Refused(report));
    }
    let (title, message) = landing_message(&change, config);
    let merging = Merging {
        method: config.land_method.as_deref(),
        title: title.as_deref(),
        message: message.as_deref(),
    };
    let head = change.head;
    let landed_as = dock
        .lander
        .land(reference, &head, &merging)
        .map_err(CheckError::Source)?;
    let line = Record::compose(
        &config.prefix,
        &RecordKind::Landed {
            landed_as: landed_as.clone(),
        },
        &head,
        by,
        &Scope::default(),
    );
    let warnings = report.findings.len();
    let receipt = dock
        .records
        .write(
            reference,
            &card::landed(line, &head, &landed_as, by, warnings).text(None),
        )
        .map(|_| ())
        .map_err(|error| error.to_string());
    Ok(Landing::Landed {
        head,
        landed_as,
        receipt,
        warned: report,
    })
}
