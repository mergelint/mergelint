use crate::check::settled;
use mergelint_model::Sha;
use mergelint_runtime::{
    Amount, Budgeted, Rounds, Spans, Spread, Stats, UNPROVEN_AFTER, budgeted, compared, spent,
    stats,
};
use serde_json::{Value, json};

pub struct Asked<'a> {
    pub limit: usize,
    pub json: bool,
    pub compare: Option<&'a str>,
    pub check: bool,
}

pub fn run(asked: &Asked<'_>) -> Result<(String, bool), String> {
    let (config, forge) = settled()?;
    if let Some(at) = asked.compare {
        let (before, landed, after) = compared(forge.history(), asked.limit, config.carries, at)
            .map_err(|error| error.to_string())?;
        return Ok((
            if asked.json {
                format!(
                    "{}\n",
                    json!({ "compared_at": landed.as_str(), "before": to_json(&before), "after": to_json(&after) })
                )
            } else {
                render_compared(&before, &landed, &after)
            },
            true,
        ));
    }
    let stats =
        stats(forge.history(), asked.limit, config.carries).map_err(|error| error.to_string())?;
    if asked.check {
        let budget = config
            .budget
            .ok_or("mergelint.toml has no [budget] to weigh the changes against")?;
        let weighed = budgeted(&stats, &budget);
        let over = weighed.iter().filter(|line| line.over).count();
        return Ok((
            if asked.json {
                format!(
                    "{}\n",
                    json!({
                        "within_budget": over == 0,
                        "budget": weighed.iter().map(|line| json!({
                            "what": line.what,
                            "spent": amount_json(line.spent),
                            "allowed": amount_json(line.allowed),
                            "over": line.over,
                        })).collect::<Vec<_>>(),
                    })
                )
            } else {
                render_budget(&weighed, over)
            },
            over == 0,
        ));
    }
    Ok((
        if asked.json {
            format!("{}\n", to_json(&stats))
        } else {
            render(&stats)
        },
        true,
    ))
}

fn amount(amount: Amount) -> String {
    match amount {
        Amount::Share { part, whole } => format!("{}% ({part} of {whole})", part * 100 / whole),
        Amount::Percent(percent) => format!("{percent}%"),
        Amount::Seconds(seconds) => spent(u64::try_from(seconds).unwrap_or(0) * 1_000),
        Amount::Count(count) => count.to_string(),
        Amount::Unknown => "not known".to_owned(),
    }
}

fn amount_json(amount: Amount) -> Value {
    match amount {
        Amount::Share { part, whole } => json!({ "part": part, "whole": whole }),
        Amount::Percent(percent) => json!({ "percent": percent }),
        Amount::Seconds(seconds) => json!({ "seconds": seconds }),
        Amount::Count(count) => json!({ "count": count }),
        Amount::Unknown => Value::Null,
    }
}

fn render_budget(weighed: &[Budgeted], over: usize) -> String {
    let mut text = String::new();
    for line in weighed {
        let word = if line.over { "over" } else { "ok  " };
        text.push_str(&format!(
            "{word}  {}: {}, at most {}\n",
            line.what,
            amount(line.spent),
            amount(line.allowed)
        ));
    }
    text.push_str(&match over {
        0 => "within budget\n".to_owned(),
        over => format!("{over} over budget\n"),
    });
    text
}

fn share(part: usize, whole: usize) -> String {
    format!("{part} of {whole}")
}

fn render_compared(before: &Stats, landed: &mergelint_model::Sha, after: &Stats) -> String {
    let at = landed.as_str().get(..12).unwrap_or(landed.as_str());
    let changes = |stats: &Stats| match stats.changes.len() {
        1 => "1 change".to_owned(),
        many => format!("{many} changes"),
    };
    let mut text = format!(
        "split at {at}: {} landed before it, {} after it\n",
        changes(before),
        changes(after)
    );
    let mut row = |what: &str, then: String, now: String| {
        text.push_str(&format!("{what}: {then}, then {now}\n"));
    };
    row(
        "failed verification before landing",
        share(before.failed_first(), before.changes.len()),
        share(after.failed_first(), after.changes.len()),
    );
    for (_, said, span) in SPANS {
        let median = |stats: &Stats| {
            stats.spread(span).map_or("not known".to_owned(), |spread| {
                format!("median {}", took(spread.median))
            })
        };
        row(said, median(before), median(after));
    }
    row(
        "verdicts that verified only what changed since an earlier one",
        share(before.built_on, before.verdicts()),
        share(after.built_on, after.verdicts()),
    );
    row(
        "reverts",
        before.reverts().to_string(),
        after.reverts().to_string(),
    );
    row(
        "landed commits that failed CI",
        share(before.red_after_landing(), before.ci_known()),
        share(after.red_after_landing(), after.ci_known()),
    );
    let unproven = |stats: &Stats| {
        stats
            .checks
            .iter()
            .filter(|cost| cost.unproven())
            .count()
            .to_string()
    };
    row(
        "checks that never failed in ten runs or more",
        unproven(before),
        unproven(after),
    );
    text
}

type Span = fn(&Spans) -> Option<i64>;

const SPANS: [(&str, &str, Span); 4] = [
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
    ("checks", "time the checks of a change took", |spans| {
        spans.checks
    }),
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
    if stats.reverts() > 0 {
        text.push_str(&format!("reverts among them: {}\n", stats.reverts()));
    }
    if stats.ci_known() > 0 {
        text.push_str(&format!(
            "landed commits that failed CI: {} of the {} CI reported on\n",
            stats.red_after_landing(),
            stats.ci_known()
        ));
    }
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
                "checks": rounds.spans.checks,
                "revert": rounds.revert,
                "red_after_landing": rounds.red,
                "landed_as": rounds.landed_as.as_ref().map(|sha| sha.as_str()),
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
        "reverts": stats.reverts(),
        "red_after_landing": stats.red_after_landing(),
        "ci_known": stats.ci_known(),
    })
}
