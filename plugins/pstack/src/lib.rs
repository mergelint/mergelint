use mergelint_engine::{Asked, Judgment, Plugin, PresetDefinition, RuleDefinition};
use mergelint_model::{
    Actor, Change, Found, Options, Record, RecordKind, Setting, SettingKind, Severity, Wanted,
};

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
                summary: "No verdict at the change's head, and none it builds on, comes from the change's author.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(author_not_verifier),
            },
            RuleDefinition {
                name: "pr-body-format",
                summary: "The description is short and its headings are pstack's, in pstack's order.",
                options: &[("max_lines", SettingKind::Number)],
                reads: &[],
                judgment: Judgment::Facts(pr_body_format),
            },
            RuleDefinition {
                name: "description-says-why",
                summary: "The description says why the change is needed.",
                options: &[],
                reads: &[],
                judgment: Judgment::Answer(Asked {
                    ask: "Does this pull request description give a reason the change is needed, beyond describing what was changed?",
                    otherwise: "the description does not say why the change is needed",
                    action: None,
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

fn author_not_verifier(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    let submitted_from = change
        .records
        .iter()
        .rev()
        .find(|record| record.kind == RecordKind::Submitted)
        .map(|record| &record.account);
    let authors_account = submitted_from.unwrap_or(&change.author);
    let the_authors = |record: &Record| {
        let same_kind = matches!(
            (&record.by, &change.author),
            (Actor::Person(_), Actor::Person(_)) | (Actor::Agent(_), Actor::Agent(_))
        );
        same_name(&record.by, &change.author) && (same_kind || record.names_who())
    };
    let from_the_authors_account = |record: &Record| {
        !the_authors(record) && !record.names_who() && same_name(&record.account, authors_account)
    };
    let at_head: Vec<&Record> = change
        .records
        .iter()
        .filter(|record| matches!(record.kind, RecordKind::Verdict(_)) && record.sha == change.head)
        .collect();
    let action = "someone who did not write the change verifies the head, then records it with `mergelint verdict <change> <verdict> --by <name>`";
    let mut found = Vec::new();
    if at_head.iter().any(|record| the_authors(record)) {
        found.push(Found::verifier(
            "the change's author recorded a verdict on its own head".to_owned(),
            action,
        ));
    }
    if at_head
        .iter()
        .any(|record| from_the_authors_account(record))
    {
        found.push(Found::verifier(
            format!(
                "a verdict on the head comes from {authors_account}, the account the author uses, and does not say who it is by"
            ),
            action,
        ));
    }
    let under = change
        .verdict_at(&change.head)
        .and_then(|newest| change.built_on(newest).ok())
        .unwrap_or_default();
    for built_on in under {
        let whose = if the_authors(built_on) {
            "the change's author recorded"
        } else if from_the_authors_account(built_on) {
            "comes from the account the author uses and does not say who it is by"
        } else {
            continue;
        };
        found.push(Found::verifier(
            format!(
                "the verdict on the head builds on one at {} that {whose}",
                built_on.sha
            ),
            "someone who did not write the change verifies the whole of it, then records it with `mergelint verdict <change> <verdict> --by <name> --whole`",
        ));
    }
    found
}

fn same_name(one: &Actor, other: &Actor) -> bool {
    one.to_string().eq_ignore_ascii_case(&other.to_string())
}

fn pr_body_format(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    let limit = match options.get("max_lines") {
        Some(Setting::Number(lines)) => *lines,
        _ => LINES,
    };
    let mut found = Vec::new();
    let lines = change.body.lines().count();
    if i64::try_from(lines).unwrap_or(i64::MAX) > limit {
        found.push(Found::author(
            format!("the description has {lines} lines; the limit is {limit}"),
            "shorten the description",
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
            None if HEADINGS.contains(&heading) => found.push(Found::author(
                format!(
                    "the heading {heading} is out of order; the order is {}",
                    HEADINGS.join(", ")
                ),
                "put the headings of the description in that order",
            )),
            None => found.push(Found::author(
                format!(
                    "the heading {heading} is not one of {}",
                    HEADINGS.join(", ")
                ),
                "rename or remove that heading in the description",
            )),
        }
    }
    found
}

fn description(change: &Change) -> String {
    format!("{}\n\n{}", change.title, change.body)
}
