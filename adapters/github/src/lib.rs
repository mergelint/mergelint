mod api;
mod pull;

pub use api::{Endpoints, GithubApi, repository_of};

use mergelint_model::Change;
use mergelint_ports::{ChangeSource, Merged, MergedSource, RecordWriter, SourceError};
use pull::read;
use serde_json::Value;
use std::process::Command;

const FIELDS: &str = "headRefOid,author,title,body,comments,files,changedFiles,statusCheckRollup";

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
                    "the GitHub CLI ({}) did not start: {error}; without it, mergelint needs GITHUB_TOKEN or GH_TOKEN, and a repository it can name, from GITHUB_REPOSITORY or an origin remote on github.com",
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
        read(&json(&printed)?, reference, &self.prefix, &self.writers)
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
                    change: read(pull, &reference, &self.prefix, &self.writers),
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
