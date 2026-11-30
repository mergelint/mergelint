use crate::oracle;
use crate::plugins;
use mergelint_adapter_local::Local;
use mergelint_engine::{Next, Report, next};
use mergelint_model::{Record, RecordKind, Role, Severity};
use mergelint_runtime::{Askers, Judged, Outside, judge as judge_change};
use serde_json::{Value, json};
use std::path::Path;

const FILE: &str = "mergelint.toml";

pub fn judge(reference: &str) -> Result<Judged, String> {
    let (config, forge, ruled) = crate::check::settled_with_rules()?;
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let reference = &crate::forge::resolved(reference)?;
    let jev = oracle::of(&config)?;
    let local = Local::new(Path::new("."));
    let outside = Outside {
        changes: forge.changes(),
        askers: Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: crate::check::process(&registry, &ruled, &forge),
        },
    };
    judge_change(outside, reference, &registry, &config).map_err(|error| match error {
        mergelint_runtime::JudgeError::Rules(error) => format!("{FILE}: {error}"),
        mergelint_runtime::JudgeError::Source(error) => error.to_string(),
    })
}

pub fn render_findings(report: &Report) -> String {
    let mut text = String::new();
    for finding in &report.findings {
        let level = match finding.severity {
            Severity::Error => "error",
            Severity::Warn | Severity::Off => "warn ",
        };
        text.push_str(&format!("{level}  {}  {}\n", finding.rule, finding.message));
    }
    text
}

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn | Severity::Off => "warn",
    }
}

fn record(record: &Record) -> Value {
    let (kind, outcome) = match &record.kind {
        RecordKind::Checks { passed } => ("checks", json!({ "passed": passed })),
        RecordKind::Verdict(verdict) => ("verdict", json!({ "verdict": verdict.token() })),
        RecordKind::Submitted => ("submit", json!({})),
        RecordKind::VerifyStarted { .. } => ("verify-start", json!({})),
        RecordKind::Landed { landed_as } => ("landed", json!({ "as": landed_as.as_str() })),
    };
    let named =
        |sha: &Option<mergelint_model::Sha>| sha.as_ref().map(|sha| sha.as_str().to_owned());
    let mut said = json!({
        "kind": kind,
        "sha": record.sha.as_str(),
        "by": record.by.to_string(),
        "account": record.account.to_string(),
        "comment": record.comment,
        "check": record.scope.check,
        "depth": record.scope.depth,
        "since": named(&record.scope.since),
        "after": named(&record.scope.after),
        "replaces": named(&record.scope.replaces),
    });
    if let (Some(said), Some(outcome)) = (said.as_object_mut(), outcome.as_object()) {
        said.extend(outcome.clone());
    }
    said
}

pub fn render_json(judged: &Judged) -> String {
    let report = &judged.report;
    let evidence = &judged.evidence;
    let findings: Vec<Value> = report
        .findings
        .iter()
        .map(|finding| {
            json!({
                "rule": finding.rule.to_string(),
                "level": level(finding.severity),
                "message": finding.message,
                "owed_by": named(finding.owed_by),
                "action": finding.action,
                "held_by": finding.held_by.as_ref().map(ToString::to_string),
            })
        })
        .collect();
    format!(
        "{}\n",
        json!({
            "can_merge": !report.blocked(),
            "head": evidence.head.as_str(),
            "records": {
                "checks": evidence.checks.iter().map(record).collect::<Vec<Value>>(),
                "verdict": evidence.verdict.as_ref().map(record),
                "replaces": evidence.replaces.iter().map(|sha| sha.as_str()).collect::<Vec<&str>>(),
            },
            "findings": findings,
        })
    )
}

pub fn render(report: &Report) -> String {
    let mut text = render_findings(report);
    text.push_str(if report.blocked() {
        "cannot merge\n"
    } else {
        "can merge\n"
    });
    text
}

pub fn role(word: &str) -> Option<Role> {
    match word {
        "author" => Some(Role::Author),
        "verifier" => Some(Role::Verifier),
        _ => None,
    }
}

fn named(role: Role) -> &'static str {
    match role {
        Role::Author => "author",
        Role::Verifier => "verifier",
        Role::Nobody => "nobody",
    }
}

pub fn held(holder: &str, reference: &str) -> String {
    format!(
        "`{holder}` started verifying this head; take it over with `mergelint verify-start {reference} --by <your name> --take-over` only if they have stopped"
    )
}

enum Turn {
    Unasked,
    Yours,
    Held(String),
    Theirs,
}

fn turn(asking: Option<Role>, who: Role, holder: Option<String>, by: Option<&str>) -> Turn {
    match (asking, holder) {
        (None, _) => Turn::Unasked,
        (Some(asking), Some(holder)) if asking == who && by != Some(holder.as_str()) => {
            Turn::Held(holder)
        }
        (Some(asking), _) if asking == who => Turn::Yours,
        (Some(_), _) => Turn::Theirs,
    }
}

pub fn render_next(
    report: &Report,
    reference: &str,
    asking: Option<Role>,
    by: Option<&str>,
) -> String {
    match next(report) {
        Next::Done => "done: can merge\n".to_owned(),
        Next::Wait { because } => format!("wait: {because}\n"),
        Next::Do {
            who,
            action,
            because,
            held_by,
        } => {
            let action = action
                .replace("<change>", reference)
                .replace("<your name>", by.unwrap_or("<your name>"));
            let holder = held_by.map(|holder| holder.to_string());
            match (turn(asking, who, holder.clone(), by), holder) {
                (Turn::Unasked, Some(holder)) => {
                    format!(
                        "{}: {action} ({because}; `{holder}` has started)\n",
                        named(who)
                    )
                }
                (Turn::Unasked, None) => format!("{}: {action} ({because})\n", named(who)),
                (Turn::Held(holder), _) => format!("wait: {}\n", held(&holder, reference)),
                (Turn::Yours, _) => format!("do: {action} ({because})\n"),
                (Turn::Theirs, _) => format!("wait: the {} acts first: {action}\n", named(who)),
            }
        }
    }
}

pub fn render_next_json(
    report: &Report,
    reference: &str,
    asking: Option<Role>,
    by: Option<&str>,
) -> String {
    let value = match next(report) {
        Next::Done => json!({ "answer": "done" }),
        Next::Wait { because } => json!({ "answer": "wait", "because": because }),
        Next::Do {
            who,
            action,
            because,
            held_by,
        } => {
            let action = action
                .replace("<change>", reference)
                .replace("<your name>", by.unwrap_or("<your name>"));
            let holder = held_by.map(|holder| holder.to_string());
            let (answer, because) = match turn(asking, who, holder.clone(), by) {
                Turn::Unasked | Turn::Yours => ("do", because),
                Turn::Held(holder) => ("wait", held(&holder, reference)),
                Turn::Theirs => ("wait", because),
            };
            json!({
                "answer": answer,
                "who": named(who),
                "action": action,
                "because": because,
                "held_by": holder,
            })
        }
    };
    format!("{value}\n")
}
