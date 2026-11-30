use mergelint_model::{Change, Moment, RecordKind, Verdict};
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Spans {
    pub to_land: Option<i64>,
    pub to_verdict: Option<i64>,
    pub verdict_to_land: Option<i64>,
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
        stats.changes.push(rounds(
            merged.reference,
            merged.title,
            &change,
            merged.merged,
        ));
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
        },
    }
}
