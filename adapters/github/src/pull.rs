use mergelint_model::{
    Actor, Approval, Change, CiCheck, Comment, Moment, Outcome, Proposed, Pull, Sha, Span, State,
};
use mergelint_ports::SourceError;
use serde_json::Value;

const WRITERS: [&str; 3] = ["OWNER", "MEMBER", "COLLABORATOR"];

fn said(comments: &[Value], writers: &[String]) -> Result<Vec<Comment>, SourceError> {
    let missing = |field: &str| SourceError(format!("GitHub gave no {field}"));
    let mut said = Vec::new();
    for comment in comments {
        let writer = comment["author"]["login"]
            .as_str()
            .ok_or_else(|| missing("comment author"))?;
        let body = comment["body"]
            .as_str()
            .ok_or_else(|| missing("comment body"))?;
        let association = comment["authorAssociation"].as_str().unwrap_or_default();
        said.push(Comment {
            writer: Actor::Person(writer.to_owned()),
            may_record: WRITERS.contains(&association)
                || writers.iter().any(|allowed| allowed == writer),
            text: body.to_owned(),
            id: comment["id"].as_str().map(str::to_owned),
            on: comment["on"].as_str().and_then(|on| Sha::parse(on).ok()),
            written: comment["createdAt"]
                .as_str()
                .and_then(|written| Moment::parse(written).ok()),
        });
    }
    Ok(said)
}

pub fn replaced(
    comments: &[Value],
    at: &Sha,
    prefix: &str,
    writers: &[String],
) -> Result<Option<Sha>, SourceError> {
    let on_commit = Pull {
        head: at.clone(),
        opened_by: Actor::Person(String::new()),
        title: String::new(),
        body: String::new(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        comments: said(comments, writers)?,
    };
    Ok(Change::assemble(on_commit, prefix).replaced_at(at).cloned())
}

pub fn read(
    pull: &Value,
    reference: &str,
    prefix: &str,
    writers: &[String],
) -> Result<Change, SourceError> {
    let missing = |field: &str| SourceError(format!("GitHub gave no {field}"));
    let text = |field: &str| pull[field].as_str().ok_or_else(|| missing(field));
    let head = Sha::parse(text("headRefOid")?)
        .map_err(|invalid| SourceError(format!("the head is {invalid}")))?;
    let login = pull["author"]["login"]
        .as_str()
        .ok_or_else(|| missing("author"))?
        .to_owned();
    let from_outside = pull["authorAssociation"]
        .as_str()
        .is_some_and(|association| !WRITERS.contains(&association) && !writers.contains(&login));
    let opened_by = if pull["author"]["is_bot"].as_bool() == Some(true) {
        Actor::Agent(login)
    } else {
        Actor::Person(login)
    };
    let comments = said(
        pull["comments"]
            .as_array()
            .ok_or_else(|| missing("comments"))?,
        writers,
    )?;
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
            "{reference} changes {changed} files and GitHub listed {}; it cannot be judged from part of its files",
            paths.len()
        )));
    }
    for file in pull["files"].as_array().into_iter().flatten() {
        if let Some(moved_from) = file["previous"].as_str()
            && !paths.iter().any(|path| path == moved_from)
        {
            paths.push(moved_from.to_owned());
        }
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
    let span = pull["commits"].as_u64().map(|commits| Span {
        base: pull["base"].as_str().and_then(|base| Sha::parse(base).ok()),
        commits,
    });
    let labels = pull["labels"]
        .as_array()
        .ok_or_else(|| missing("labels"))?
        .iter()
        .map(|label| {
            label
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| missing("label name"))
        })
        .collect::<Result<Vec<String>, SourceError>>()?;
    if pull["labelsTotal"].as_u64() != u64::try_from(labels.len()).ok() {
        return Err(SourceError(format!(
            "{reference} has more labels than GitHub listed; it cannot be judged from part of them"
        )));
    }
    let approvals = match &pull["approvals"] {
        Value::Null => Vec::new(),
        Value::Array(approvals) => approvals
            .iter()
            .map(|approval| {
                Ok(Approval {
                    by: approval["by"]
                        .as_str()
                        .ok_or_else(|| missing("approver"))?
                        .to_owned(),
                    at: approval["at"]
                        .as_str()
                        .and_then(|at| Sha::parse(at).ok())
                        .ok_or_else(|| missing("commit an approval is for"))?,
                })
            })
            .collect::<Result<Vec<Approval>, SourceError>>()?,
        _ => return Err(missing("approvals")),
    };
    let proposed = Proposed {
        draft: pull["isDraft"]
            .as_bool()
            .ok_or_else(|| missing("isDraft"))?,
        labels,
        into: pull["baseRefName"].as_str().map(str::to_owned),
        default_branch: pull["defaultBranch"].as_str().map(str::to_owned),
        onto: match &pull["onto"] {
            Value::Null => None,
            onto => Some(
                onto.as_str()
                    .and_then(|onto| Sha::parse(onto).ok())
                    .ok_or_else(|| missing("commit the branch it merges into is at"))?,
            ),
        },
        approvals,
        from_outside,
        behind: None,
        state: match pull["state"].as_str() {
            None | Some("OPEN") => State::Open,
            Some("CLOSED") => State::Closed,
            Some("MERGED") => State::Merged,
            Some(other) => return Err(SourceError(format!("GitHub gave the state {other}"))),
        },
        number: pull["number"].as_u64(),
    };
    let pull = Pull {
        head,
        opened_by,
        title: text("title")?.to_owned(),
        body: text("body")?.to_owned(),
        paths,
        ci,
        span,
        comments,
        proposed,
    };
    Ok(Change::assemble(pull, prefix))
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
