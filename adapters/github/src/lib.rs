use mergelint_model::{Actor, Change, CiCheck, Comment, Outcome, Pull, Sha};
use mergelint_ports::{ChangeSource, Merged, MergedSource, RecordWriter, SourceError};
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

impl Github {
    fn run(&self, arguments: &[&str], failed: &str) -> Result<Vec<u8>, SourceError> {
        let output = Command::new(&self.program)
            .args(arguments)
            .output()
            .map_err(|error| {
                SourceError(format!(
                    "the GitHub CLI ({}) did not start: {error}",
                    self.program
                ))
            })?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(SourceError(format!(
                "{failed}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
    }

    fn read(&self, pull: &Value, reference: &str) -> Result<Change, SourceError> {
        let missing = |field: &str| SourceError(format!("the GitHub CLI gave no {field}"));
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

fn json(printed: &[u8]) -> Result<Value, SourceError> {
    serde_json::from_slice(printed)
        .map_err(|error| SourceError(format!("the GitHub CLI printed no JSON: {error}")))
}

impl ChangeSource for Github {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        let printed = self.run(
            &["pr", "view", "--json", FIELDS, "--", reference],
            &format!("the pull request {reference} could not be read"),
        )?;
        self.read(&json(&printed)?, reference)
    }
}

impl MergedSource for Github {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        let printed = self.run(
            &[
                "pr",
                "list",
                "--state",
                "merged",
                "--limit",
                &limit.to_string(),
                "--json",
                &format!("number,{FIELDS}"),
            ],
            "the merged pull requests could not be listed",
        )?;
        let listed = json(&printed)?;
        let pulls = listed
            .as_array()
            .ok_or_else(|| SourceError("the GitHub CLI gave no list".to_owned()))?;
        Ok(pulls
            .iter()
            .map(|pull| {
                let reference = format!("#{}", pull["number"].as_u64().unwrap_or_default());
                Merged {
                    title: pull["title"].as_str().unwrap_or_default().to_owned(),
                    change: self.read(pull, &reference),
                    reference,
                }
            })
            .collect())
    }
}

impl RecordWriter for Github {
    fn write(&self, reference: &str, comment: &str) -> Result<(), SourceError> {
        self.run(
            &["pr", "comment", "--body", comment, "--", reference],
            &format!("the record could not be written to the pull request {reference}"),
        )
        .map(|_| ())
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
