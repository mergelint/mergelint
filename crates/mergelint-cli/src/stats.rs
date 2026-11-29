use crate::check::settled;
use mergelint_model::Sha;
use mergelint_runtime::{Rounds, Spans, Spread, Stats, stats};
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
    })
}
