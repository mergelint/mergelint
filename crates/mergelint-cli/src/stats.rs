use crate::check::settled;
use mergelint_model::Sha;
use mergelint_runtime::{Rounds, Spans, Spread, Stats, UNPROVEN_AFTER, stats};
use serde_json::{Value, json};

pub fn run(limit: usize, as_json: bool) -> Result<String, String> {
    let (config, forge) = settled()?;
    let stats = stats(forge.history(), limit, config.carries).map_err(|error| error.to_string())?;
    Ok(if as_json {
        format!("{}\n", to_json(&stats))
    } else {
        render(&stats)
    })
}

type Span = fn(&Spans) -> Option<i64>;

const SPANS: [(&str, &str, Span); 3] = [
    ("to_land", "from the first checks to landing", |spans| {
        spans.to_land
    }),
    (
        "to_verdict",
        "from the first checks to the passing verdict",
        |spans| spans.to_verdict,
    ),
    (
        "verdict_to_land",
        "from the passing verdict to landing",
        |spans| spans.verdict_to_land,
    ),
];

fn took(seconds: i64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3_600 => format!("{}m", seconds / 60),
        _ => format!("{}h{:02}m", seconds / 3_600, seconds % 3_600 / 60),
    }
}

fn spent(millis: u64) -> String {
    match millis {
        0..1_000 => "<1s".to_owned(),
        _ => took(i64::try_from(millis / 1_000).unwrap_or(i64::MAX)),
    }
}

fn named(reference: &str) -> &str {
    match Sha::parse(reference) {
        Ok(_) => reference.get(..12).unwrap_or(reference),
        Err(_) => reference,
    }
}

fn render(stats: &Stats) -> String {
    let read = stats.changes.len();
    let unread = match stats.unread {
        0 => String::new(),
        unread => format!(" ({unread} more could not be read)"),
    };
    let mut text = format!(
        "changes that reached the default branch: {read}{unread}\nfailed verification before landing: {} of {read}\ncarried across a rebase: {} of {read}\n",
        stats.failed_first(),
        stats.carried()
    );
    for (_, said, span) in SPANS {
        if let Some(Spread {
            median,
            longest,
            of,
        }) = stats.spread(span)
        {
            text.push_str(&format!(
                "{said}: median {}, longest {}, of {of}\n",
                took(median),
                took(longest)
            ));
        }
    }
    let depths: Vec<String> = stats
        .depths()
        .into_iter()
        .map(|(depth, changes)| match depth {
            Some(depth) => format!("{depth} {changes}"),
            None => format!("no depth named {changes}"),
        })
        .collect();
    if !depths.is_empty() {
        text.push_str(&format!("landed at the depth: {}\n", depths.join(", ")));
    }
    if !stats.hotspots.is_empty() {
        text.push_str("touched by a quarter of them or more:\n");
        for (path, changes) in &stats.hotspots {
            text.push_str(&format!("  {changes}  {path}\n"));
        }
    }
    if !stats.checks.is_empty() {
        text.push_str("time the checks took, where it was recorded:\n");
        for cost in &stats.checks {
            let caught = match (cost.failed, cost.changes_failed) {
                (0, _) => "never failed".to_owned(),
                (1, _) => "failed once".to_owned(),
                (times, 1) => format!("failed {times} times, on 1 change"),
                (times, changes) => format!("failed {times} times, on {changes} changes"),
            };
            text.push_str(&format!(
                "  {}  {} runs, median {}, 90% under {}, slowest {}, {} in all; {caught}\n",
                cost.name,
                cost.runs,
                spent(cost.median),
                spent(cost.ninetieth),
                spent(cost.slowest),
                spent(cost.total)
            ));
        }
        let unproven: Vec<&str> = stats
            .checks
            .iter()
            .filter(|cost| cost.unproven())
            .map(|cost| cost.name.as_str())
            .collect();
        if !unproven.is_empty() {
            text.push_str(&format!(
                "never failed in {UNPROVEN_AFTER} runs or more: {}; does what they catch earn the time they take?\n",
                unproven.join(", ")
            ));
        }
    }
    if stats.built_on > 0 {
        text.push_str(&format!(
            "verdicts that verified only what changed since an earlier one: {} of {}\n",
            stats.built_on,
            stats.verdicts()
        ));
    }
    let failed: Vec<&Rounds> = stats
        .changes
        .iter()
        .filter(|rounds| rounds.fails > 0)
        .collect();
    if !failed.is_empty() {
        text.push_str("failed verification first:\n");
        for rounds in failed {
            let span = rounds
                .spans
                .to_land
                .map(|seconds| format!(", {} to land", took(seconds)))
                .unwrap_or_default();
            text.push_str(&format!(
                "  {}  {} FAIL of {} verdicts{span}  {}\n",
                named(&rounds.reference),
                rounds.fails,
                rounds.verdicts,
                rounds.title
            ));
        }
    }
    text
}

fn to_json(stats: &Stats) -> Value {
    let mut spans = serde_json::Map::new();
    for (key, _, span) in SPANS {
        spans.insert(
            key.to_owned(),
            stats.spread(span).map_or(Value::Null, |spread| {
                json!({ "median": spread.median, "longest": spread.longest, "of": spread.of })
            }),
        );
    }
    let rounds: Vec<Value> = stats
        .changes
        .iter()
        .map(|rounds| {
            json!({
                "change": rounds.reference,
                "title": rounds.title,
                "verdicts": rounds.verdicts,
                "fails": rounds.fails,
                "depth": rounds.depth,
                "carried": rounds.carried,
                "to_land": rounds.spans.to_land,
                "to_verdict": rounds.spans.to_verdict,
                "verdict_to_land": rounds.spans.verdict_to_land,
            })
        })
        .collect();
    json!({
        "changes": stats.changes.len(),
        "unread": stats.unread,
        "failed_first": stats.failed_first(),
        "carried": stats.carried(),
        "spans": spans,
        "depths": stats.depths().into_iter().map(|(depth, changes)| json!({ "depth": depth, "changes": changes })).collect::<Vec<_>>(),
        "hotspots": stats.hotspots.iter().map(|(path, changes)| json!({ "path": path, "changes": changes })).collect::<Vec<_>>(),
        "rounds": rounds,
        "checks": stats.checks.iter().map(|cost| json!({
            "check": cost.name,
            "runs": cost.runs,
            "total_ms": cost.total,
            "median_ms": cost.median,
            "ninetieth_ms": cost.ninetieth,
            "slowest_ms": cost.slowest,
            "failed": cost.failed,
            "changes_failed": cost.changes_failed,
            "unproven": cost.unproven(),
        })).collect::<Vec<_>>(),
        "verdicts": stats.verdicts(),
        "built_on": stats.built_on,
    })
}
