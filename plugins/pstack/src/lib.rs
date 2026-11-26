use mergelint_engine::{Asked, Judgment, Plugin, PresetDefinition, RuleDefinition};
use mergelint_model::{Change, Options, RecordKind, Setting, SettingKind, Severity};

const HEADINGS: [&str; 6] = [
    "Why",
    "What changed",
    "Scope",
    "Tradeoffs",
    "Blast Radius",
    "Verification",
];

const LINES: i64 = 40;

pub fn plugin() -> Plugin {
    Plugin {
        name: "pstack",
        rules: vec![
            RuleDefinition {
                name: "author-not-verifier",
                summary: "No verdict at the change's head comes from the change's author.",
                options: &[],
                judgment: Judgment::Facts(author_not_verifier),
            },
            RuleDefinition {
                name: "pr-body-format",
                summary: "The description is short and its headings are pstack's, in pstack's order.",
                options: &[("max_lines", SettingKind::Number)],
                judgment: Judgment::Facts(pr_body_format),
            },
            RuleDefinition {
                name: "description-says-why",
                summary: "The description says why the change is needed.",
                options: &[],
                judgment: Judgment::Answer(Asked {
                    ask: "Does this pull request description give a reason the change is needed, beyond describing what was changed?",
                    otherwise: "the description does not say why the change is needed",
                    state: description,
                }),
            },
        ],
        presets: vec![PresetDefinition {
            name: "recommended",
            levels: &[
                ("mergelint/checks-pass-at-head", Severity::Error),
                ("mergelint/verdict-covers-head", Severity::Error),
                ("pstack/author-not-verifier", Severity::Error),
                ("pstack/pr-body-format", Severity::Error),
            ],
        }],
    }
}

fn author_not_verifier(change: &Change, _: &Options) -> Vec<String> {
    let own = change.records.iter().any(|record| {
        matches!(record.kind, RecordKind::Verdict(_))
            && record.sha == change.head
            && record.by == change.author
    });
    if own {
        vec!["the change's author recorded a verdict on its own head".to_owned()]
    } else {
        Vec::new()
    }
}

fn pr_body_format(change: &Change, options: &Options) -> Vec<String> {
    let limit = match options.get("max_lines") {
        Some(Setting::Number(lines)) => *lines,
        _ => LINES,
    };
    let mut found = Vec::new();
    let lines = change.body.lines().count();
    if i64::try_from(lines).unwrap_or(i64::MAX) > limit {
        found.push(format!(
            "the description has {lines} lines; the limit is {limit}"
        ));
    }
    let mut next = 0;
    for heading in change
        .body
        .lines()
        .filter_map(|line| line.strip_prefix("## "))
        .map(str::trim)
    {
        match HEADINGS[next..].iter().position(|known| *known == heading) {
            Some(offset) => next += offset + 1,
            None if HEADINGS.contains(&heading) => found.push(format!(
                "the heading {heading} is out of order; the order is {}",
                HEADINGS.join(", ")
            )),
            None => found.push(format!(
                "the heading {heading} is not one of {}",
                HEADINGS.join(", ")
            )),
        }
    }
    found
}

fn description(change: &Change) -> String {
    format!("{}\n\n{}", change.title, change.body)
}
