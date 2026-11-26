use mergelint_engine::{Judgment, Plugin, PresetDefinition, RuleDefinition};
use mergelint_model::{Change, Found, Options, Outcome, RecordKind, Severity, Verdict};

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

fn checks_pass_at_head(change: &Change, _: &Options) -> Vec<Found> {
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
            "fix what the checks found, push, then run `mergelint check <pull request>`",
        )],
        None => vec![Found::author(
            format!("no checks were recorded at head {}", change.head),
            "run `mergelint check <pull request>` in a clean checkout of the head",
        )],
    }
}

fn ci_passes(change: &Change, _: &Options) -> Vec<Found> {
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

fn verdict_covers_head(change: &Change, _: &Options) -> Vec<Found> {
    let newest = change
        .records
        .iter()
        .rev()
        .find_map(|record| match record.kind {
            RecordKind::Verdict(verdict) if record.sha == change.head => Some(verdict),
            _ => None,
        });
    match newest {
        Some(verdict) if verdict.passes() => Vec::new(),
        Some(Verdict::Fail) => vec![Found::author(
            format!("the newest verdict at head {} is FAIL", change.head),
            "address what the verifier found and push a new commit",
        )],
        Some(verdict) => vec![Found::verifier(
            format!(
                "the newest verdict at head {} is {}",
                change.head,
                verdict.token()
            ),
            "verify the head where it can be run, then record it with `mergelint verdict <pull request> <verdict> --by <your name>`",
        )],
        None => vec![Found::verifier(
            format!("no verdict was recorded at head {}", change.head),
            "verify the head, then record it with `mergelint verdict <pull request> <verdict> --by <your name>`",
        )],
    }
}

fn records_hold_together(change: &Change, _: &Options) -> Vec<Found> {
    change.rejected.iter().cloned().map(Found::nobody).collect()
}
