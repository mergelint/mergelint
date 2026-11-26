use mergelint_model::{Actor, Change, Sha};
use mergelint_ports::{ChangeSource, SourceError};
use serde_json::Value;
use std::process::Command;

const FIELDS: &str = "headRefOid,author,title,body,comments";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Github {
    program: String,
    prefix: String,
}

impl Github {
    pub fn new(program: &str, prefix: &str) -> Self {
        Self {
            program: program.to_owned(),
            prefix: prefix.to_owned(),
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
            comments.push((Actor::Person(writer.to_owned()), body.to_owned()));
        }
        Ok(Change::assemble(
            head,
            opened_by,
            text("title")?.to_owned(),
            text("body")?.to_owned(),
            &comments,
            &self.prefix,
        ))
    }
}
