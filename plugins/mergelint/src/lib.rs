use mergelint_engine::{Judgment, Plugin, PresetDefinition, RuleDefinition};
use mergelint_model::{Change, Options, RecordKind, Severity};

pub fn plugin() -> Plugin {
    Plugin {
        name: "mergelint",
        rules: vec![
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
                ("mergelint/verdict-covers-head", Severity::Error),
                ("mergelint/records-hold-together", Severity::Warn),
            ],
        }],
    }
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
