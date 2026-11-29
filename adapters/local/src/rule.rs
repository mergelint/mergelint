use crate::Local;
use mergelint_model::{Change, Found, Outcome, Record, RecordKind, RuleId};
use mergelint_ports::RuleCommand;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn outcome(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Passed => "passed",
        Outcome::Failed => "failed",
        Outcome::Pending => "pending",
    }
}

fn record(record: &Record) -> Value {
    let mut said = json!({ "sha": record.sha.as_str(), "by": record.by.to_string() });
    let (kind, more) = match &record.kind {
        RecordKind::Submitted => ("submit", None),
        RecordKind::Checks { passed } => ("checks", Some(("passed", json!(passed)))),
        RecordKind::VerifyStarted { .. } => ("verify-start", None),
        RecordKind::Verdict(verdict) => ("verdict", Some(("verdict", json!(verdict.token())))),
        RecordKind::Landed { landed_as } => ("landed", Some(("as", json!(landed_as.as_str())))),
    };
    said["kind"] = json!(kind);
    if let Some((key, value)) = more {
        said[key] = value;
    }
    said
}

fn described(rule: &RuleId, change: &Change) -> Value {
    json!({
        "rule": rule.to_string(),
        "head": change.head.as_str(),
        "author": change.author.to_string(),
        "title": change.title,
        "body": change.body,
        "paths": change.paths,
        "span": change.span.as_ref().map(|span| json!({
            "base": span.base.as_ref().map(|base| base.as_str()),
            "commits": span.commits,
        })),
        "ci": change
            .ci
            .iter()
            .map(|check| json!({ "name": check.name, "outcome": outcome(check.outcome) }))
            .collect::<Vec<_>>(),
        "records": change.records.iter().map(record).collect::<Vec<_>>(),
        "draft": change.proposed.draft,
        "labels": change.proposed.labels,
        "into": change.proposed.into,
        "default_branch": change.proposed.default_branch,
    })
}

fn found(said: &Value) -> Result<Found, String> {
    let message = said["message"]
        .as_str()
        .filter(|message| !message.trim().is_empty())
        .ok_or("it gave a finding without a message")?
        .to_owned();
    let action = said["action"]
        .as_str()
        .filter(|action| !action.trim().is_empty());
    match (said["owed_by"].as_str().unwrap_or("author"), action) {
        ("author", Some(action)) => Ok(Found::author(message, action)),
        ("verifier", Some(action)) => Ok(Found::verifier(message, action)),
        ("nobody", _) => Ok(Found::nobody(message)),
        ("author" | "verifier", None) => Err(format!(
            "it gave the finding \"{message}\" without the action that answers it"
        )),
        (other, _) => Err(format!(
            "it gave a finding owed by \"{other}\"; use author, verifier or nobody"
        )),
    }
}

impl RuleCommand for Local {
    fn judge(&self, rule: &RuleId, command: &str, change: &Change) -> Result<Vec<Found>, String> {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("it did not start: {error}"))?;
        let input = described(rule, change).to_string().into_bytes();
        let feeding = child
            .stdin
            .take()
            .map(|mut stdin| std::thread::spawn(move || stdin.write_all(&input)));
        let output = child
            .wait_with_output()
            .map_err(|error| format!("it did not finish: {error}"))?;
        if let Some(feeding) = feeding {
            let _ = feeding.join();
        }
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(match (output.status.code(), said.trim()) {
                (Some(code), "") => format!("it exited with {code}"),
                (Some(code), said) => format!("it exited with {code}: {said}"),
                (None, _) => "it was stopped by a signal".to_owned(),
            });
        }
        let reply: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("it printed no JSON: {error}"))?;
        reply["findings"]
            .as_array()
            .ok_or("its JSON has no list of findings")?
            .iter()
            .map(found)
            .collect()
    }
}
