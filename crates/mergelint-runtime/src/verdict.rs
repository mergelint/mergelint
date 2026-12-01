use crate::card;
use mergelint_config::Config;
use mergelint_engine::{Next, evaluate, next, wanted_since};
use mergelint_model::{Actor, Record, RecordKind, Scope, Sha, Verdict, Wanted};

use crate::check::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub head: Sha,
    pub standing: Result<String, String>,
    pub after: Option<Sha>,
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
        &config.protect,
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
        &config.protect,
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
        let before = crate::collected(bench.askers, bench.changes, reference, rules, &before);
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
