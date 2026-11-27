use mergelint_engine::{Judgment, Plugin, PresetDefinition, RuleDefinition};
use mergelint_model::{Change, Found, Options, Outcome, RecordKind, Severity, Verdict, Wanted};

pub fn plugin() -> Plugin {
    Plugin {
        name: "mergelint",
        rules: vec![
            RuleDefinition {
                name: "checks-pass-at-head",
                summary: "The newest checks recorded at the change's head passed.",
                options: &[],
                judgment: Judgment::Facts(checks_pass_at_head),
            },
            RuleDefinition {
                name: "ci-passes",
                summary: "Every CI check the forge reports for the change's head passed.",
                options: &[],
                judgment: Judgment::Facts(ci_passes),
            },
            RuleDefinition {
                name: "verdict-covers-head",
                summary: "The newest verdict recorded at the change's head passes.",
                options: &[],
                judgment: Judgment::Facts(verdict_covers_head),
            },
            RuleDefinition {
                name: "records-hold-together",
                summary: "Every record on the change can be read.",
                options: &[],
                judgment: Judgment::Facts(records_hold_together),
            },
        ],
        presets: vec![PresetDefinition {
            name: "recommended",
            levels: &[
                ("mergelint/checks-pass-at-head", Severity::Error),
                ("mergelint/verdict-covers-head", Severity::Error),
                ("mergelint/records-hold-together", Severity::Warn),
            ],
        }],
    }
}

fn checks_pass_at_head(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    let newest = change
        .records
        .iter()
        .rev()
        .find_map(|record| match record.kind {
            RecordKind::Checks { passed } if record.sha == change.head => Some(passed),
            _ => None,
        });
    match newest {
        Some(true) => Vec::new(),
        Some(false) => vec![Found::author(
            format!("the newest checks at head {} failed", change.head),
            "fix what the checks found, push, then run `mergelint check <change>`",
        )],
        None => vec![Found::author(
            format!("no checks were recorded at head {}", change.head),
            "run `mergelint check <change>` in a clean checkout of the head",
        )],
    }
}

fn ci_passes(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    if change.ci.is_empty() {
        return vec![Found::nobody(format!(
            "the forge reports no CI checks for head {}",
            change.head
        ))];
    }
    change
        .ci
        .iter()
        .filter_map(|check| match check.outcome {
            Outcome::Passed => None,
            Outcome::Failed => Some(Found::author(
                format!("the CI check \"{}\" failed", check.name),
                "fix what makes that CI check fail and push",
            )),
            Outcome::Pending => Some(Found::nobody(format!(
                "the CI check \"{}\" has not finished",
                check.name
            ))),
        })
        .collect()
}

fn asked_of_the_verifier(wanted: &Wanted, place: &str) -> String {
    let how = match (&wanted.depth, &wanted.ask) {
        (Some(depth), Some(ask)) => format!(" at the depth `{depth}` ({ask})"),
        (Some(depth), None) => format!(" at the depth `{depth}`"),
        (None, _) => String::new(),
    };
    format!(
        "verify the head{place}{how}, then record it with `mergelint verdict <change> <verdict> --by <your name>`"
    )
}

fn verdict_covers_head(change: &Change, _: &Options, wanted: &Wanted) -> Vec<Found> {
    let newest = change
        .records
        .iter()
        .rev()
        .find_map(|record| match record.kind {
            RecordKind::Verdict(verdict) if record.sha == change.head => {
                Some((verdict, record.scope.depth.as_deref()))
            }
            _ => None,
        });
    match newest {
        Some((Verdict::Fail, _)) => vec![Found::author(
            format!("the newest verdict at head {} is FAIL", change.head),
            "address what the verifier found and push a new commit",
        )],
        _ if !wanted.needs_verdict() => Vec::new(),
        Some((verdict, depth)) if verdict.passes() && wanted.covered_at(depth) => Vec::new(),
        Some((verdict, depth)) if verdict.passes() => vec![
            Found::verifier(
                format!(
                    "the newest verdict at head {} was given at the depth `{}`, which does not cover what this change asks for",
                    change.head,
                    depth.unwrap_or_default()
                ),
                &asked_of_the_verifier(wanted, ""),
            )
            .held_by(change.verifying()),
        ],
        Some((verdict, _)) => vec![Found::verifier(
            format!(
                "the newest verdict at head {} is {}",
                change.head,
                verdict.token()
            ),
            &asked_of_the_verifier(wanted, " where it can be run"),
        )
        .held_by(change.verifying())],
        None => vec![Found::verifier(
            format!("no verdict was recorded at head {}", change.head),
            &asked_of_the_verifier(wanted, ""),
        )
        .held_by(change.verifying())],
    }
}

fn records_hold_together(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    change.rejected.iter().cloned().map(Found::nobody).collect()
}
