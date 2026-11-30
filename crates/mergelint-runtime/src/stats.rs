use mergelint_config::Budget;
use mergelint_model::{Change, Moment, Outcome, RecordKind, Sha, Verdict};
use mergelint_ports::{Merged, MergedSource, SourceError};
use std::collections::BTreeMap;

const HOTSPOTS_AT_MOST: usize = 10;
pub const UNPROVEN_AFTER: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rounds {
    pub reference: String,
    pub title: String,
    pub verdicts: usize,
    pub fails: usize,
    pub depth: Option<String>,
    pub carried: bool,
    pub spans: Spans,
    pub revert: bool,
    pub red: Option<bool>,
    pub landed_as: Option<Sha>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spans {
    pub to_land: Option<i64>,
    pub to_verdict: Option<i64>,
    pub verdict_to_land: Option<i64>,
    pub checks: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spread {
    pub median: i64,
    pub longest: i64,
    pub of: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCost {
    pub name: String,
    pub runs: usize,
    pub total: u64,
    pub median: u64,
    pub ninetieth: u64,
    pub slowest: u64,
    pub failed: usize,
    pub changes_failed: usize,
}

impl CheckCost {
    pub fn unproven(&self) -> bool {
        self.failed == 0 && self.runs >= UNPROVEN_AFTER
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stats {
    pub changes: Vec<Rounds>,
    pub unread: usize,
    pub hotspots: Vec<(String, usize)>,
    pub checks: Vec<CheckCost>,
    pub built_on: usize,
}

impl Stats {
    pub fn failed_first(&self) -> usize {
        self.changes
            .iter()
            .filter(|rounds| rounds.fails > 0)
            .count()
    }

    pub fn carried(&self) -> usize {
        self.changes.iter().filter(|rounds| rounds.carried).count()
    }

    pub fn spread(&self, span: fn(&Spans) -> Option<i64>) -> Option<Spread> {
        let mut seconds: Vec<i64> = self
            .changes
            .iter()
            .filter_map(|rounds| span(&rounds.spans))
            .collect();
        seconds.sort_unstable();
        let middle = seconds.len() / 2;
        let median = match seconds.len() {
            0 => return None,
            length if length % 2 == 1 => seconds[middle],
            _ => (seconds[middle - 1] + seconds[middle]) / 2,
        };
        Some(Spread {
            median,
            longest: seconds[seconds.len() - 1],
            of: seconds.len(),
        })
    }

    pub fn reverts(&self) -> usize {
        self.changes.iter().filter(|rounds| rounds.revert).count()
    }

    pub fn red_after_landing(&self) -> usize {
        self.changes
            .iter()
            .filter(|rounds| rounds.red == Some(true))
            .count()
    }

    pub fn ci_known(&self) -> usize {
        self.changes
            .iter()
            .filter(|rounds| rounds.red.is_some())
            .count()
    }

    pub fn verdicts(&self) -> usize {
        self.changes.iter().map(|rounds| rounds.verdicts).sum()
    }

    pub fn depths(&self) -> Vec<(Option<String>, usize)> {
        let mut counted: BTreeMap<Option<String>, usize> = BTreeMap::new();
        for rounds in &self.changes {
            *counted.entry(rounds.depth.clone()).or_default() += 1;
        }
        counted.into_iter().collect()
    }
}

pub fn stats(
    history: &dyn MergedSource,
    limit: usize,
    carries: bool,
) -> Result<Stats, SourceError> {
    Ok(summed(history.merged(limit)?, carries))
}

fn summed(merged: Vec<Merged>, carries: bool) -> Stats {
    let mut stats = Stats::default();
    let mut touched: BTreeMap<String, usize> = BTreeMap::new();
    let mut runs: BTreeMap<String, Runs> = BTreeMap::new();
    for merged in merged {
        let Ok(change) = merged.change else {
            stats.unread += 1;
            continue;
        };
        let change = if carries { change.carrying() } else { change };
        for path in &change.paths {
            *touched.entry(path.clone()).or_default() += 1;
        }
        let mut failed_here: Vec<&str> = Vec::new();
        for record in &change.records {
            let (RecordKind::Checks { passed }, Some(name), Some(took)) =
                (&record.kind, &record.scope.check, record.scope.took)
            else {
                continue;
            };
            let kept = runs.entry(name.clone()).or_default();
            kept.took.push(took);
            if !passed {
                kept.failed += 1;
                if !failed_here.contains(&name.as_str()) {
                    failed_here.push(name);
                    kept.changes_failed += 1;
                }
            }
        }
        stats.built_on += change
            .records
            .iter()
            .filter(|record| record.verified() && record.scope.after.is_some())
            .count();
        let mut counted = rounds(merged.reference, merged.title, &change, merged.merged);
        counted.revert = reverts(&counted.title);
        counted.red = merged.landed_ci.and_then(|outcome| match outcome {
            Outcome::Passed => Some(false),
            Outcome::Failed => Some(true),
            Outcome::Pending => None,
        });
        counted.landed_as = merged.landed_as;
        stats.changes.push(counted);
    }
    let read = stats.changes.len();
    let mut hotspots: Vec<(String, usize)> = touched
        .into_iter()
        .filter(|(_, changes)| *changes >= 2 && *changes * 4 >= read)
        .collect();
    hotspots.sort_by(|(one, many), (other, more)| more.cmp(many).then(one.cmp(other)));
    hotspots.truncate(HOTSPOTS_AT_MOST);
    stats.hotspots = hotspots;
    let mut checks: Vec<CheckCost> = runs
        .into_iter()
        .map(|(name, mut kept)| {
            kept.took.sort_unstable();
            let at =
                |share: usize| kept.took[(kept.took.len() * share).div_ceil(100).saturating_sub(1)];
            CheckCost {
                name,
                runs: kept.took.len(),
                total: kept.took.iter().sum(),
                median: at(50),
                ninetieth: at(90),
                slowest: kept.took[kept.took.len() - 1],
                failed: kept.failed,
                changes_failed: kept.changes_failed,
            }
        })
        .collect();
    checks.sort_by(|one, other| other.total.cmp(&one.total).then(one.name.cmp(&other.name)));
    stats.checks = checks;
    stats
}

#[derive(Debug, Default)]
struct Runs {
    took: Vec<u64>,
    failed: usize,
    changes_failed: usize,
}

fn between(from: Option<Moment>, to: Option<Moment>) -> Option<i64> {
    from.zip(to)
        .map(|(from, to)| to.seconds_since(from))
        .filter(|seconds| *seconds >= 0)
}

fn rounds(reference: String, title: String, change: &Change, merged: Option<Moment>) -> Rounds {
    let verdicts: Vec<_> = change
        .records
        .iter()
        .filter(|record| record.verified())
        .collect();
    let passed = verdicts.iter().rev().find(|record| {
        record.sha == change.head
            && matches!(record.kind, RecordKind::Verdict(verdict) if verdict.passes())
    });
    let first_checks = change
        .records
        .iter()
        .filter(|record| matches!(record.kind, RecordKind::Checks { .. }))
        .filter_map(|record| record.written)
        .min();
    let landed = change
        .records
        .iter()
        .filter(|record| matches!(record.kind, RecordKind::Landed { .. }))
        .filter_map(|record| record.written)
        .max()
        .or(merged);
    let verdict_written = passed.and_then(|record| record.written);
    Rounds {
        reference,
        title,
        verdicts: verdicts.len(),
        fails: verdicts
            .iter()
            .filter(|record| record.kind == RecordKind::Verdict(Verdict::Fail))
            .count(),
        depth: passed.and_then(|record| record.scope.depth.clone()),
        carried: change.records.iter().any(|record| {
            matches!(record.kind, RecordKind::Checks { .. })
                && record.sha == change.head
                && record.scope.replaces.is_some()
        }),
        spans: Spans {
            to_land: between(first_checks, landed),
            to_verdict: between(first_checks, verdict_written),
            verdict_to_land: between(verdict_written, landed),
            checks: checks_took(change),
        },
        revert: false,
        red: None,
        landed_as: None,
    }
}

fn checks_took(change: &Change) -> Option<i64> {
    let took: Vec<u64> = change
        .records
        .iter()
        .filter(|record| {
            matches!(record.kind, RecordKind::Checks { .. }) && record.scope.check.is_some()
        })
        .filter_map(|record| record.scope.took)
        .collect();
    (!took.is_empty()).then(|| i64::try_from(took.iter().sum::<u64>() / 1_000).unwrap_or(i64::MAX))
}

fn reverts(title: &str) -> bool {
    title.starts_with("Revert \"") || title.starts_with("revert:") || title.starts_with("revert(")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsplit {
    Source(SourceError),
    NotFound { at: String, read: usize },
    Ambiguous(String),
}

impl std::fmt::Display for Unsplit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source(error) => write!(formatter, "{error}"),
            Self::NotFound { at, read } => write!(
                formatter,
                "{at} is not one of the last {read} changes that reached the default branch; name the commit a change landed as, or read more with --limit"
            ),
            Self::Ambiguous(at) => write!(
                formatter,
                "{at} names more than one of the changes read; give more of the commit's hash"
            ),
        }
    }
}

pub fn compared(
    history: &dyn MergedSource,
    limit: usize,
    carries: bool,
    at: &str,
) -> Result<(Stats, Sha, Stats), Unsplit> {
    let merged = history.merged(limit).map_err(Unsplit::Source)?;
    let read = merged.len();
    let named = |merged: &Merged| {
        let landed = merged.landed_as.as_ref().map(Sha::as_str);
        let head = merged
            .change
            .as_ref()
            .ok()
            .map(|change| change.head.as_str());
        merged.reference == at
            || (at.len() >= 7
                && (landed.is_some_and(|sha| sha.starts_with(at))
                    || head.is_some_and(|sha| sha.starts_with(at))))
    };
    let found: Vec<usize> = merged
        .iter()
        .enumerate()
        .filter(|(_, merged)| named(merged))
        .map(|(index, _)| index)
        .collect();
    let index = match found.as_slice() {
        [index] => *index,
        [] => {
            return Err(Unsplit::NotFound {
                at: at.to_owned(),
                read,
            });
        }
        _ => return Err(Unsplit::Ambiguous(at.to_owned())),
    };
    let mut merged = merged;
    let before = merged.split_off(index + 1);
    let pivot = merged.pop();
    let landed = pivot
        .and_then(|pivot| {
            pivot
                .landed_as
                .or(pivot.change.ok().map(|change| change.head))
        })
        .ok_or_else(|| Unsplit::NotFound {
            at: at.to_owned(),
            read,
        })?;
    Ok((summed(before, carries), landed, summed(merged, carries)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    Share { part: usize, whole: usize },
    Percent(u32),
    Seconds(i64),
    Count(usize),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budgeted {
    pub what: &'static str,
    pub spent: Amount,
    pub allowed: Amount,
    pub over: bool,
}

pub fn budgeted(stats: &Stats, budget: &Budget) -> Vec<Budgeted> {
    let mut said = Vec::new();
    let mut weigh = |what: &'static str, spent: Amount, allowed: Amount| {
        let over = match (spent, allowed) {
            (Amount::Share { part, whole }, Amount::Percent(allowed)) => {
                part * 100 > usize::try_from(allowed).unwrap_or(usize::MAX) * whole
            }
            (Amount::Seconds(spent), Amount::Seconds(allowed)) => spent > allowed,
            (Amount::Count(spent), Amount::Count(allowed)) => spent > allowed,
            _ => false,
        };
        said.push(Budgeted {
            what,
            spent,
            allowed,
            over,
        });
    };
    let read = stats.changes.len();
    if let Some(percent) = budget.failed_first_percent {
        let spent = match read {
            0 => Amount::Unknown,
            whole => Amount::Share {
                part: stats.failed_first(),
                whole,
            },
        };
        weigh(
            "failed verification before landing",
            spent,
            Amount::Percent(percent),
        );
    }
    let median = |span: fn(&Spans) -> Option<i64>| {
        stats
            .spread(span)
            .map_or(Amount::Unknown, |spread| Amount::Seconds(spread.median))
    };
    let minutes = |minutes: u64| Amount::Seconds(i64::try_from(minutes * 60).unwrap_or(i64::MAX));
    if let Some(allowed) = budget.to_land_minutes {
        weigh(
            "median from the first checks to landing",
            median(|spans| spans.to_land),
            minutes(allowed),
        );
    }
    if let Some(allowed) = budget.check_minutes {
        weigh(
            "median time the checks of a change took",
            median(|spans| spans.checks),
            minutes(allowed),
        );
    }
    if let Some(allowed) = budget.reverts {
        weigh(
            "reverts",
            Amount::Count(stats.reverts()),
            Amount::Count(allowed),
        );
    }
    if let Some(allowed) = budget.red_after_landing {
        weigh(
            "changes whose landed commit failed CI",
            Amount::Count(stats.red_after_landing()),
            Amount::Count(allowed),
        );
    }
    if let Some(allowed) = budget.unproven_checks {
        weigh(
            "checks that never failed in ten runs or more",
            Amount::Count(stats.checks.iter().filter(|cost| cost.unproven()).count()),
            Amount::Count(allowed),
        );
    }
    said
}
