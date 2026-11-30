use crate::pull::read;
use crate::{
    Github, HEAD, OWN, PULL, Repository, Since, between, commit_sheet, in_order, partial, shaped,
};
use mergelint_model::{Change, Moment, Outcome, Record, RecordKind, Sha};
use mergelint_ports::{Merged, SourceError};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const LINE: &str = "query($owner: String!, $name: String!, $from: String!) { repository(owner: $owner, name: $name) { object(expression: $from) { ... on Commit { history(first: 100) { nodes { oid parents(first: 1) { nodes { oid } } } } } } } }";
const LANDED: &str = "fragment landed on Commit { oid statusCheckRollup { state } associatedPullRequests(first: 5) { nodes { merged mergedAt baseRefName mergeCommit { oid } repository { nameWithOwner } ...pull } } }";
const TIP: &str = "HEAD";
pub(crate) const LOOKED_AT_ONCE: usize = 10;

#[derive(Debug)]
enum Seen {
    Pull(Value),
    Direct(Value),
}

#[derive(Debug, Default)]
struct Line {
    first_parents: HashMap<Sha, Option<Sha>>,
}

fn unshaped(what: &str) -> SourceError {
    SourceError(format!(
        "GitHub's answer about {what} is not in a shape mergelint knows; the default branch cannot be audited"
    ))
}

pub(crate) fn each(shas: &[Sha], fragment: &str) -> String {
    shas.iter()
        .enumerate()
        .map(|(index, sha)| format!(" c{index}: object(oid: \"{sha}\") {{ ...{fragment} }}"))
        .collect()
}

fn says_since(change: &Change) -> Option<Sha> {
    let newest = |wanted: fn(&RecordKind) -> bool| -> Option<&Record> {
        change
            .records
            .iter()
            .rev()
            .find(|record| record.sha == change.head && wanted(&record.kind))
    };
    newest(|kind| matches!(kind, RecordKind::Verdict(_)))
        .or_else(|| newest(|kind| matches!(kind, RecordKind::Checks { .. })))
        .and_then(|record| record.scope.since.clone())
}

impl Github {
    fn line_from(
        &self,
        at: &Repository,
        line: &mut Line,
        from: &str,
    ) -> Result<Option<Sha>, SourceError> {
        let data = self.query(
            LINE,
            json!({ "owner": at.owner, "name": at.name, "from": from }),
        )?;
        let object = &data["repository"]["object"];
        if object.is_null() && from == TIP {
            return Ok(None);
        }
        let history = object["history"]["nodes"]
            .as_array()
            .ok_or_else(|| unshaped("the history of the default branch"))?;
        let mut first = None;
        for node in history {
            let sha = node["oid"]
                .as_str()
                .and_then(|oid| Sha::parse(oid).ok())
                .ok_or_else(|| unshaped("the history of the default branch"))?;
            let parent = node["parents"]["nodes"][0]["oid"]
                .as_str()
                .and_then(|oid| Sha::parse(oid).ok());
            first.get_or_insert_with(|| sha.clone());
            line.first_parents.insert(sha, parent);
        }
        Ok(first)
    }

    fn first_parent(
        &self,
        at: &Repository,
        line: &mut Line,
        sha: &Sha,
    ) -> Result<Option<Sha>, SourceError> {
        if !line.first_parents.contains_key(sha) {
            self.line_from(at, line, sha.as_str())?;
        }
        line.first_parents
            .get(sha)
            .cloned()
            .ok_or_else(|| unshaped(&format!("the history before {sha}")))
    }

    fn look(
        &self,
        at: &Repository,
        shas: &[Sha],
        seen: &mut HashMap<Sha, Seen>,
        rolled: &mut HashMap<Sha, Option<Outcome>>,
    ) -> Result<(), SourceError> {
        let data = self.query(
            &format!(
                "query($owner: String!, $name: String!, $comments: String, $files: String) {{ repository(owner: $owner, name: $name) {{ nameWithOwner defaultBranchRef {{ name }}{} }} }} {LANDED} {PULL} {HEAD}",
                each(shas, "landed")
            ),
            json!({ "owner": at.owner, "name": at.name, "comments": null, "files": null }),
        )?;
        let repository = &data["repository"];
        let here = repository["nameWithOwner"]
            .as_str()
            .ok_or_else(|| unshaped("the repository"))?;
        let default = repository["defaultBranchRef"]["name"]
            .as_str()
            .ok_or_else(|| unshaped("the default branch"))?;
        let mut direct = Vec::new();
        for (index, sha) in shas.iter().enumerate() {
            let commit = &repository[format!("c{index}")];
            if commit["oid"].as_str() != Some(sha.as_str()) {
                return Err(unshaped(&format!("the commit {sha}")));
            }
            rolled.insert(
                sha.clone(),
                match commit["statusCheckRollup"]["state"].as_str() {
                    Some("SUCCESS") => Some(Outcome::Passed),
                    Some("FAILURE" | "ERROR") => Some(Outcome::Failed),
                    Some(_) => Some(Outcome::Pending),
                    None => None,
                },
            );
            let brought_in = commit["associatedPullRequests"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|pull| {
                    pull["merged"].as_bool() == Some(true)
                        && pull["repository"]["nameWithOwner"].as_str() == Some(here)
                        && (pull["baseRefName"].as_str() == Some(default)
                            || pull["mergeCommit"]["oid"].as_str() == Some(sha.as_str()))
                });
            match brought_in {
                Some(pull) => {
                    seen.insert(sha.clone(), Seen::Pull(pull.clone()));
                }
                None => direct.push(sha.clone()),
            }
        }
        if direct.is_empty() {
            return Ok(());
        }
        let data = self.query(
            &format!(
                "query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{{} }} }} {OWN} {HEAD}",
                each(&direct, "own")
            ),
            json!({ "owner": at.owner, "name": at.name }),
        )?;
        for (index, sha) in direct.into_iter().enumerate() {
            let commit = &data["repository"][format!("c{index}")];
            if commit["oid"].as_str() != Some(sha.as_str()) {
                return Err(unshaped(&format!("the commit {sha}")));
            }
            seen.insert(sha, Seen::Direct(commit.clone()));
        }
        Ok(())
    }

    fn pulled(&self, at: &Repository, node: &Value, number: u64) -> Merged {
        let reference = format!("#{number}");
        let pull = if partial(node) {
            self.pull(at, number)
        } else {
            self.head_of_pull(at, node)
                .and_then(|head| self.with_old_paths(at, number, in_order(shaped(node, head))))
        };
        Merged {
            title: node["title"].as_str().unwrap_or_default().to_owned(),
            change: pull.and_then(|pull| read(&pull, &reference, &self.prefix, &self.writers)),
            reference,
            merged: node["mergedAt"]
                .as_str()
                .and_then(|merged| Moment::parse(merged).ok()),
            landed_as: None,
            landed_ci: None,
        }
    }

    fn pushed(
        &self,
        at: &Repository,
        sha: &Sha,
        commit: &Value,
    ) -> Result<(Result<Change, SourceError>, Option<Sha>), SourceError> {
        let head = self
            .head(at, sha.as_str(), commit)
            .and_then(|head| self.with_replaced(at, sha, head));
        let sheet = |since: Since| {
            head.clone().and_then(|head| {
                read(
                    &commit_sheet(commit, head, since),
                    sha.as_str(),
                    &self.prefix,
                    &self.writers,
                )
            })
        };
        let first_parent = &commit["parents"]["nodes"][0]["oid"];
        let alone = self.files_of(at, sha).and_then(|files| {
            sheet(Since {
                files,
                base: first_parent.clone(),
                commits: 1,
                before: Vec::new(),
            })
        });
        let Some(base) = alone.as_ref().ok().and_then(says_since) else {
            return Ok((alone, None));
        };
        if first_parent.as_str() == Some(base.as_str()) {
            return Ok((alone, None));
        }
        let compared = match self.compared(at, base.as_str(), sha, self.listed_between()) {
            Ok(compared) => compared,
            Err(error) if error.0.contains("(HTTP 404)") => return Ok((alone, None)),
            Err(error) => return Err(error),
        };
        if compared["status"].as_str() != Some("ahead") {
            return Ok((alone, None));
        }
        let ranged = between(&compared, base.as_str(), sha).and_then(|since| {
            let head = self.with_what_was_said_before(at, sha, head.clone()?, &since.before)?;
            read(
                &commit_sheet(commit, head, since),
                sha.as_str(),
                &self.prefix,
                &self.writers,
            )
        });
        Ok((ranged, Some(base)))
    }

    pub(crate) fn landed(&self, at: &Repository, limit: usize) -> Result<Vec<Merged>, SourceError> {
        let mut line = Line::default();
        let mut seen = HashMap::new();
        let mut rolled = HashMap::new();
        let mut listed = HashSet::new();
        let mut found = Vec::new();
        let mut next = self.line_from(at, &mut line, TIP)?;
        while found.len() < limit {
            let Some(sha) = next.take() else {
                break;
            };
            if !seen.contains_key(&sha) {
                let mut ahead = vec![sha.clone()];
                while ahead.len() < LOOKED_AT_ONCE.min(limit - found.len()) {
                    match self.first_parent(at, &mut line, &ahead[ahead.len() - 1])? {
                        Some(parent) if !seen.contains_key(&parent) => ahead.push(parent),
                        _ => break,
                    }
                }
                self.look(at, &ahead, &mut seen, &mut rolled)?;
            }
            next = match seen.get(&sha) {
                Some(Seen::Pull(node)) => {
                    let number = node["number"]
                        .as_u64()
                        .ok_or_else(|| unshaped(&format!("the pull request of {sha}")))?;
                    if listed.insert(number) {
                        let mut merged = self.pulled(at, node, number);
                        merged.landed_as = Some(sha.clone());
                        merged.landed_ci = rolled.get(&sha).copied().flatten();
                        found.push(merged);
                    }
                    self.first_parent(at, &mut line, &sha)?
                }
                Some(Seen::Direct(commit)) => {
                    let (change, since) = self.pushed(at, &sha, commit)?;
                    found.push(Merged {
                        reference: sha.to_string(),
                        title: commit["messageHeadline"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                        change,
                        merged: None,
                        landed_as: Some(sha.clone()),
                        landed_ci: rolled.get(&sha).copied().flatten(),
                    });
                    match since {
                        Some(base) => Some(base),
                        None => self.first_parent(at, &mut line, &sha)?,
                    }
                }
                None => return Err(unshaped(&format!("the commit {sha}"))),
            };
        }
        Ok(found)
    }
}
