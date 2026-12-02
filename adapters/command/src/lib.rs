use mergelint_model::{
    Actor, Approval, Change, CiCheck, Comment, FileLines, Moment, Outcome, Proposed, Pull, Sha,
    Span, State,
};
use mergelint_ports::{
    ChangeSource, Lander, Merged, MergedSource, Merging, RecordWriter, RulesSource, SourceError,
    Title,
};
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandForge {
    command: String,
    prefix: String,
    writers: Vec<String>,
}

impl CommandForge {
    pub fn new(command: &str, prefix: &str, writers: &[String]) -> Self {
        Self {
            command: command.to_owned(),
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
        }
    }

    fn run(&self, arguments: &[&str], input: Option<&str>) -> Result<Vec<u8>, SourceError> {
        let asked = arguments.join(" ");
        let failed = |detail: String| {
            SourceError(format!(
                "the forge command ({} {asked}) {detail}",
                self.command
            ))
        };
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(format!("{} \"$@\"", self.command))
            .arg("mergelint")
            .args(arguments)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| failed(format!("did not start: {error}")))?;
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            stdin
                .write_all(input.as_bytes())
                .map_err(|error| failed(format!("did not take its input: {error}")))?;
        }
        let output = child
            .wait_with_output()
            .map_err(|error| failed(format!("did not finish: {error}")))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(failed(format!(
                "failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }

    fn read(&self, pull: &Value) -> Result<Change, SourceError> {
        let missing = |field: &str| SourceError(format!("the forge command gave no {field}"));
        let text = |value: &Value, field: &str| {
            value[field]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| missing(field))
        };
        let list = |field: &str| pull[field].as_array().ok_or_else(|| missing(field));
        let head = Sha::parse(&text(pull, "head")?)
            .map_err(|invalid| SourceError(format!("the head is {invalid}")))?;
        let opener = text(&pull["opened_by"], "name")?;
        let opened_by = if pull["opened_by"]["agent"].as_bool() == Some(true) {
            Actor::Agent(opener)
        } else {
            Actor::Person(opener)
        };
        let mut paths = Vec::new();
        for path in list("paths")? {
            paths.push(path.as_str().ok_or_else(|| missing("path"))?.to_owned());
        }
        let mut ci = Vec::new();
        for check in list("ci")? {
            let outcome = match check["outcome"].as_str() {
                Some("passed") => Outcome::Passed,
                Some("pending") => Outcome::Pending,
                _ => Outcome::Failed,
            };
            ci.push(CiCheck {
                name: text(check, "name")?,
                outcome,
            });
        }
        let mut comments = Vec::new();
        for comment in list("comments")? {
            let writer = text(comment, "writer")?;
            let written = match comment.get("written") {
                None | Some(Value::Null) => None,
                Some(Value::String(written)) => {
                    Some(Moment::parse(written).map_err(|invalid| {
                        SourceError(format!("a comment's written: {invalid}"))
                    })?)
                }
                Some(_) => {
                    return Err(SourceError(
                        "a comment's written is not text, such as 2026-11-27T04:15:25Z".to_owned(),
                    ));
                }
            };
            let id = match comment.get("id") {
                None | Some(Value::Null) => None,
                Some(Value::String(id)) => Some(id.clone()),
                Some(Value::Number(id)) if id.is_u64() => Some(id.to_string()),
                Some(_) => {
                    return Err(SourceError(
                        "a comment's id is not text or a whole number".to_owned(),
                    ));
                }
            };
            comments.push(Comment {
                may_record: comment["may_record"].as_bool() == Some(true)
                    || self.writers.contains(&writer),
                writer: Actor::Person(writer),
                text: text(comment, "text")?,
                id,
                on: None,
                written,
            });
        }
        let base = match pull["base"].as_str() {
            Some(base) => Some(
                Sha::parse(base)
                    .map_err(|invalid| SourceError(format!("the base is {invalid}")))?,
            ),
            None => None,
        };
        let span = pull["commits"]
            .as_u64()
            .map(|commits| Span { base, commits });
        let labels = match &pull["labels"] {
            Value::Null => Vec::new(),
            Value::Array(labels) => labels
                .iter()
                .map(|label| {
                    label
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| SourceError("a label is not text".to_owned()))
                })
                .collect::<Result<Vec<String>, SourceError>>()?,
            _ => return Err(SourceError("labels is not a list".to_owned())),
        };
        let branch = |field: &str| match &pull[field] {
            Value::Null => Ok(None),
            Value::String(name) => Ok(Some(name.clone())),
            _ => Err(SourceError(format!("{field} is not text"))),
        };
        let approvals = match &pull["approvals"] {
            Value::Null => Vec::new(),
            Value::Array(approvals) => approvals
                .iter()
                .map(|approval| {
                    Ok(Approval {
                        by: text(approval, "by")?,
                        at: approval["at"]
                            .as_str()
                            .and_then(|at| Sha::parse(at).ok())
                            .ok_or_else(|| {
                                SourceError("an approval's at is not a commit".to_owned())
                            })?,
                    })
                })
                .collect::<Result<Vec<Approval>, SourceError>>()?,
            _ => return Err(SourceError("approvals is not a list".to_owned())),
        };
        let proposed = Proposed {
            draft: match &pull["draft"] {
                Value::Null => false,
                Value::Bool(draft) => *draft,
                _ => return Err(SourceError("draft is not true or false".to_owned())),
            },
            labels,
            into: branch("into")?,
            default_branch: branch("default_branch")?,
            approvals,
            from_outside: match &pull["from_outside"] {
                Value::Null => false,
                Value::Bool(outside) => *outside,
                _ => return Err(SourceError("from_outside is not true or false".to_owned())),
            },
            behind: match &pull["behind"] {
                Value::Null => None,
                behind => Some(Ok(behind.as_u64().ok_or_else(|| {
                    SourceError("behind is not a whole number of commits".to_owned())
                })?)),
            },
            state: match &pull["state"] {
                Value::Null => State::Open,
                Value::String(state) if state == "open" => State::Open,
                Value::String(state) if state == "closed" => State::Closed,
                Value::String(state) if state == "merged" => State::Merged,
                _ => {
                    return Err(SourceError(
                        "state is not open, closed or merged".to_owned(),
                    ));
                }
            },
            number: match &pull["number"] {
                Value::Null => None,
                number => Some(
                    number
                        .as_u64()
                        .ok_or_else(|| SourceError("number is not a whole number".to_owned()))?,
                ),
            },
        };
        let lines = given_lines(&pull["lines"])?;
        let pull = Pull {
            head,
            opened_by,
            title: text(pull, "title")?,
            body: text(pull, "body")?,
            paths,
            ci,
            span,
            comments,
            proposed,
        };
        Ok(Change {
            lines,
            ..Change::assemble(pull, &self.prefix)
        })
    }
}

fn json(printed: &[u8]) -> Result<Value, SourceError> {
    serde_json::from_slice(printed)
        .map_err(|error| SourceError(format!("the forge command printed no JSON: {error}")))
}

impl RulesSource for CommandForge {
    fn rules(&self) -> Result<Option<String>, SourceError> {
        texted(&json(&self.run(&["rules"], None)?)?)
    }

    fn rules_at(&self, commit: &Sha) -> Result<Option<String>, SourceError> {
        texted(&json(&self.run(&["rules", commit.as_str()], None)?)?)
    }
}

fn texted(reply: &Value) -> Result<Option<String>, SourceError> {
    match reply.get("text") {
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(Value::Null) => Ok(None),
        _ => Err(SourceError(
            "the forge command's reply to rules has no text, neither mergelint.toml nor null"
                .to_owned(),
        )),
    }
}

impl ChangeSource for CommandForge {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        self.read(&json(&self.run(&["change", reference], None)?)?)
    }
}

impl MergedSource for CommandForge {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        let listed = json(&self.run(&["merged", &limit.to_string()], None)?)?;
        let pulls = listed
            .as_array()
            .ok_or_else(|| SourceError("the forge command gave no list".to_owned()))?;
        Ok(pulls
            .iter()
            .map(|entry| {
                let merged = match &entry["merged_at"] {
                    Value::Null => Ok(None),
                    Value::String(merged) => Moment::parse(merged)
                        .map(Some)
                        .map_err(|invalid| SourceError(format!("merged_at: {invalid}"))),
                    _ => Err(SourceError(
                        "merged_at is not text, such as 2026-11-27T04:15:25Z".to_owned(),
                    )),
                };
                let change = match (entry["error"].as_str(), &merged) {
                    (Some(problem), _) => Err(SourceError(problem.to_owned())),
                    (None, Err(invalid)) => Err(invalid.clone()),
                    (None, Ok(_)) => self.read(&entry["change"]),
                };
                Merged {
                    reference: entry["reference"].as_str().unwrap_or_default().to_owned(),
                    title: entry["change"]["title"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    change,
                    merged: merged.ok().flatten(),
                    landed_as: entry["landed_as"]
                        .as_str()
                        .and_then(|sha| Sha::parse(sha).ok()),
                    landed_ci: match entry["landed_ci"].as_str() {
                        Some("passed") => Some(Outcome::Passed),
                        Some("failed") => Some(Outcome::Failed),
                        Some("pending") => Some(Outcome::Pending),
                        _ => None,
                    },
                }
            })
            .collect())
    }
}

impl Lander for CommandForge {
    fn land(&self, reference: &str, head: &Sha, merging: &Merging<'_>) -> Result<Sha, SourceError> {
        let mut asked = vec!["land", reference, head.as_str()];
        asked.extend(merging.method);
        let written = (merging.title.is_some() || merging.message.is_some()).then(|| {
            serde_json::json!({
                "title": merging.title.map(Title::text),
                "message": merging.message
            })
        });
        let written = written.map(|written| written.to_string());
        let landed = json(&self.run(&asked, written.as_deref())?).unwrap_or_default();
        landed["landed_as"]
            .as_str()
            .and_then(|sha| Sha::parse(sha).ok())
            .ok_or_else(|| {
                SourceError(
                    "the forge command did not say which commit the change landed as; it may be landed all the same, and nothing was recorded on it"
                        .to_owned(),
                )
            })
    }

    fn ready(&self, reference: &str, head: &Sha) -> Result<(), SourceError> {
        self.run(&["ready", reference, head.as_str()], None)
            .map(|_| ())
    }
}

impl RecordWriter for CommandForge {
    fn write(&self, reference: &str, comment: &str) -> Result<Option<String>, SourceError> {
        self.run(&["record", reference], Some(comment))
            .map(|_| None)
    }

    fn amend(&self, _: &str, _: &str, _: &str) -> Result<(), SourceError> {
        Ok(())
    }

    fn retire(&self, _: &[String]) -> Result<(), SourceError> {
        Ok(())
    }
}

fn given_lines(lines: &Value) -> Result<Option<Result<Vec<FileLines>, String>>, SourceError> {
    let listed = match lines {
        Value::Null => return Ok(None),
        Value::Array(listed) => listed,
        _ => return Err(SourceError("lines is not a list".to_owned())),
    };
    let strings = |file: &Value, field: &str| -> Result<Vec<String>, SourceError> {
        match &file[field] {
            Value::Null => Ok(Vec::new()),
            Value::Array(lines) => lines
                .iter()
                .map(|line| {
                    line.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| SourceError(format!("a line {field} is not text")))
                })
                .collect(),
            _ => Err(SourceError(format!("a file's {field} is not a list"))),
        }
    };
    listed
        .iter()
        .map(|file| {
            let path = file["path"]
                .as_str()
                .ok_or_else(|| SourceError("a file in lines has no path".to_owned()))?;
            match &file["left_out"] {
                Value::Bool(true) => Ok(FileLines::left_out(path)),
                Value::Null | Value::Bool(false) => Ok(FileLines {
                    path: path.to_owned(),
                    added: strings(file, "added")?,
                    removed: strings(file, "removed")?,
                    left_out: false,
                }),
                _ => Err(SourceError(
                    "a file's left_out is not true or false".to_owned(),
                )),
            }
        })
        .collect::<Result<Vec<FileLines>, SourceError>>()
        .map(|files| Some(Ok(files)))
}
