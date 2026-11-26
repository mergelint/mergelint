use mergelint_model::{Actor, Change, CiCheck, Comment, Outcome, Pull, Sha};
use mergelint_ports::{ChangeSource, RecordWriter, SourceError};
use serde_json::Value;
use std::process::Command;

const FIELDS: &str = "headRefOid,author,title,body,comments,files,changedFiles,statusCheckRollup";
const WRITERS: [&str; 3] = ["OWNER", "MEMBER", "COLLABORATOR"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Github {
    program: String,
    prefix: String,
    writers: Vec<String>,
}

impl Github {
    pub fn new(program: &str, prefix: &str, writers: &[String]) -> Self {
        Self {
            program: program.to_owned(),
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
        }
    }
}

impl ChangeSource for Github {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        let output = Command::new(&self.program)
            .args(["pr", "view", "--json", FIELDS, "--", reference])
            .output()
            .map_err(|error| {
                SourceError(format!(
                    "the GitHub CLI ({}) did not start: {error}",
                    self.program
                ))
            })?;
        if !output.status.success() {
            return Err(SourceError(format!(
                "the pull request {reference} could not be read: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        let missing = |field: &str| SourceError(format!("the GitHub CLI gave no {field}"));
        let pull: Value = serde_json::from_slice(&output.stdout)
            .map_err(|error| SourceError(format!("the GitHub CLI printed no JSON: {error}")))?;
        let text = |field: &str| pull[field].as_str().ok_or_else(|| missing(field));
        let head = Sha::parse(text("headRefOid")?)
            .map_err(|invalid| SourceError(format!("the head is {invalid}")))?;
        let login = pull["author"]["login"]
            .as_str()
            .ok_or_else(|| missing("author"))?
            .to_owned();
        let opened_by = if pull["author"]["is_bot"].as_bool() == Some(true) {
            Actor::Agent(login)
        } else {
            Actor::Person(login)
        };
        let mut comments = Vec::new();
        for comment in pull["comments"]
            .as_array()
            .ok_or_else(|| missing("comments"))?
        {
            let writer = comment["author"]["login"]
                .as_str()
                .ok_or_else(|| missing("comment author"))?;
            let body = comment["body"]
                .as_str()
                .ok_or_else(|| missing("comment body"))?;
            let association = comment["authorAssociation"].as_str().unwrap_or_default();
            comments.push(Comment {
                writer: Actor::Person(writer.to_owned()),
                may_record: WRITERS.contains(&association)
                    || self.writers.iter().any(|allowed| allowed == writer),
                text: body.to_owned(),
            });
        }
        let mut paths = Vec::new();
        for file in pull["files"].as_array().ok_or_else(|| missing("files"))? {
            let path = file["path"].as_str().ok_or_else(|| missing("file path"))?;
            paths.push(path.to_owned());
        }
        let changed = pull["changedFiles"]
            .as_u64()
            .ok_or_else(|| missing("changedFiles"))?;
        if u64::try_from(paths.len()).ok() != Some(changed) {
            return Err(SourceError(format!(
                "the pull request {reference} changes {changed} files and the GitHub CLI listed {}; it cannot be judged from part of its files",
                paths.len()
            )));
        }
        let mut ci = Vec::new();
        for check in pull["statusCheckRollup"]
            .as_array()
            .ok_or_else(|| missing("statusCheckRollup"))?
        {
            let name = check["name"]
                .as_str()
                .or_else(|| check["context"].as_str())
                .ok_or_else(|| missing("CI check name"))?;
            ci.push(CiCheck {
                name: name.to_owned(),
                outcome: outcome(check),
            });
        }
        let pull = Pull {
            head,
            opened_by,
            title: text("title")?.to_owned(),
            body: text("body")?.to_owned(),
            paths,
            ci,
            comments,
        };
        Ok(Change::assemble(pull, &self.prefix))
    }
}

impl RecordWriter for Github {
    fn write(&self, reference: &str, comment: &str) -> Result<(), SourceError> {
        let output = Command::new(&self.program)
            .args(["pr", "comment", "--body", comment, "--", reference])
            .output()
            .map_err(|error| {
                SourceError(format!(
                    "the GitHub CLI ({}) did not start: {error}",
                    self.program
                ))
            })?;
        if output.status.success() {
            Ok(())
        } else {
            Err(SourceError(format!(
                "the record could not be written to the pull request {reference}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }
}

fn outcome(check: &Value) -> Outcome {
    let word = |field: &str| check[field].as_str().unwrap_or_default();
    match (word("status"), word("conclusion"), word("state")) {
        ("COMPLETED", "SUCCESS" | "NEUTRAL" | "SKIPPED", _) | ("", "", "SUCCESS") => {
            Outcome::Passed
        }
        ("COMPLETED", _, _) | ("", "", "FAILURE" | "ERROR") => Outcome::Failed,
        ("QUEUED" | "IN_PROGRESS" | "WAITING" | "PENDING" | "REQUESTED", _, _)
        | ("", "", "PENDING" | "EXPECTED") => Outcome::Pending,
        _ => Outcome::Failed,
    }
}
