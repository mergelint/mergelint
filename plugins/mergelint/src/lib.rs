use mergelint_engine::{Judgment, Plugin, PresetDefinition, RuleDefinition};
use mergelint_model::{Change, Options, Outcome, RecordKind, Severity};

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

fn checks_pass_at_head(change: &Change, _: &Options) -> Vec<String> {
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
        Some(false) => vec![format!("the newest checks at head {} failed", change.head)],
        None => vec![format!("no checks were recorded at head {}", change.head)],
    }
}

fn ci_passes(change: &Change, _: &Options) -> Vec<String> {
    if change.ci.is_empty() {
        return vec![format!(
            "the forge reports no CI checks for head {}",
            change.head
        )];
    }
    change
        .ci
        .iter()
        .filter_map(|check| match check.outcome {
            Outcome::Passed => None,
            Outcome::Failed => Some(format!("the CI check \"{}\" failed", check.name)),
            Outcome::Pending => Some(format!("the CI check \"{}\" has not finished", check.name)),
        })
        .collect()
}

fn verdict_covers_head(change: &Change, _: &Options) -> Vec<String> {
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
        Some(verdict) => vec![format!(
            "the newest verdict at head {} is {verdict:?}",
            change.head
        )],
        None => vec![format!("no verdict was recorded at head {}", change.head)],
    }
}

fn records_hold_together(change: &Change, _: &Options) -> Vec<String> {
    change.rejected.clone()
}
