use crate::Local;
use mergelint_model::{Brief, Found, Record, RecordKind, RuleId, Sha};
use mergelint_ports::{MessageCommand, RuleCommand};
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

pub fn record_json(record: &Record) -> Value {
    let (kind, outcome) = match &record.kind {
        RecordKind::Submitted => ("submit", json!({})),
        RecordKind::Checks { passed } => ("checks", json!({ "passed": passed })),
        RecordKind::VerifyStarted { from } => ("verify-start", json!({ "from": from })),
        RecordKind::Verdict(verdict) => ("verdict", json!({ "verdict": verdict.token() })),
        RecordKind::Landed { landed_as } => ("landed", json!({ "as": landed_as.as_str() })),
    };
    let named = |sha: &Option<Sha>| sha.as_ref().map(|sha| sha.as_str().to_owned());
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
        "ms": record.scope.took,
        "fields": record.fields,
    });
    if let (Some(said), Some(outcome)) = (said.as_object_mut(), outcome.as_object()) {
        said.extend(outcome.clone());
    }
    said
}

fn described(brief: &Brief<'_>) -> Value {
    json!({
        "head": brief.head.as_str(),
        "author": brief.author.to_string(),
        "title": brief.title,
        "body": brief.body,
        "paths": brief.paths,
        "span": brief.span.map(|span| json!({
            "base": span.base.as_ref().map(|base| base.as_str()),
            "commits": span.commits,
        })),
        "ci": brief
            .ci
            .iter()
            .map(|check| json!({ "name": check.name, "outcome": check.outcome.word() }))
            .collect::<Vec<_>>(),
        "records": brief.records.iter().map(record_json).collect::<Vec<_>>(),
        "draft": brief.draft,
        "labels": brief.labels,
        "into": brief.into,
        "default_branch": brief.default_branch,
        "onto": brief.onto.map(Sha::as_str),
        "number": brief.number,
        "state": brief.state.word(),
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

impl Local {
    fn fed(&self, command: &str, input: &Value) -> Result<Vec<u8>, String> {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(&self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("it did not start: {error}"))?;
        let input = input.to_string().into_bytes();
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
        Ok(output.stdout)
    }
}

impl RuleCommand for Local {
    fn judge(&self, rule: &RuleId, command: &str, brief: &Brief<'_>) -> Result<Vec<Found>, String> {
        let mut input = described(brief);
        input["rule"] = json!(rule.to_string());
        let reply: Value = serde_json::from_slice(&self.fed(command, &input)?)
            .map_err(|error| format!("it printed no JSON: {error}"))?;
        reply["findings"]
            .as_array()
            .ok_or("its JSON has no list of findings")?
            .iter()
            .map(found)
            .collect()
    }
}

impl MessageCommand for Local {
    fn message(
        &self,
        command: &str,
        brief: &Brief<'_>,
        trailers: &[String],
    ) -> Result<String, String> {
        let mut input = described(brief);
        input["trailers"] = json!(trailers);
        String::from_utf8(self.fed(command, &input)?)
            .map_err(|_| "it printed something that is not UTF-8 text".to_owned())
    }
}
