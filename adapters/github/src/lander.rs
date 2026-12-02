use super::*;
use mergelint_ports::Title;

const DRAFT: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { id isDraft headRefOid } } }";
const READY: &str = "mutation($id: ID!) { markPullRequestReadyForReview(input: {pullRequestId: $id}) { pullRequest { isDraft } } }";
const DEFAULT_BRANCH: &str = "query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { defaultBranchRef { name target { oid } } } }";
const MERGED: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { merged headRefOid mergeCommit { oid } } } }";

impl Lander for Github {
    fn ready(&self, reference: &str, head: &Sha) -> Result<(), SourceError> {
        self.admits(reference)?;
        let Place::Pull(at, number) = self.place(reference)? else {
            return Err(SourceError(format!(
                "{reference} is a commit, and only a pull request can be a draft"
            )));
        };
        let data = self.query(
            DRAFT,
            json!({ "owner": at.owner, "name": at.name, "number": number }),
        )?;
        let pull = &data["repository"]["pullRequest"];
        if pull["headRefOid"].as_str() != Some(head.as_str()) {
            return Err(SourceError(format!(
                "the pull request {number} is no longer at {head}, the head that was judged; nothing was marked ready"
            )));
        }
        if pull["isDraft"].as_bool() == Some(false) {
            return Ok(());
        }
        let id = pull["id"].as_str().ok_or_else(|| {
            SourceError(format!("GitHub gave no id for the pull request {number}"))
        })?;
        let marked = self.query(READY, json!({ "id": id }))?;
        match marked["markPullRequestReadyForReview"]["pullRequest"]["isDraft"].as_bool() {
            Some(false) => Ok(()),
            _ => Err(SourceError(format!(
                "GitHub did not say the pull request {number} is ready for review"
            ))),
        }
    }

    fn admits(&self, reference: &str) -> Result<(), SourceError> {
        let here = self.repository.as_ref().ok_or_else(|| {
            SourceError(format!(
                "mergelint cannot tell which repository this is, so it cannot tell that {reference} is in it; set GITHUB_REPOSITORY to owner/name, or add an origin remote"
            ))
        })?;
        let Some((host, Place::Pull(at, _) | Place::Commit(at, _))) = linked(reference) else {
            return Ok(());
        };
        let same = |left: &str, right: &str| left.eq_ignore_ascii_case(right);
        if same(&host, &self.host) && same(&at.owner, &here.owner) && same(&at.name, &here.name) {
            return Ok(());
        }
        Err(SourceError(format!(
            "{reference} is in {host}/{}/{}, and this is {}/{}/{}; mergelint lands a change or marks it ready only from its own repository, by the mergelint.toml that is there",
            at.owner, at.name, self.host, here.owner, here.name
        )))
    }

    fn takes_message(&self, reference: &str) -> Result<(), SourceError> {
        match self.place(reference)? {
            Place::Pull(..) => Ok(()),
            Place::Commit(..) => Err(SourceError(format!(
                "{reference} names a commit, which lands by moving the default branch forward to it and keeps its own message, so it takes no message; land it without one, or through a pull request that it heads"
            ))),
        }
    }

    fn land(&self, reference: &str, head: &Sha, merging: &Merging<'_>) -> Result<Sha, SourceError> {
        self.admits(reference)?;
        let landed = match self.place(reference)? {
            Place::Pull(at, number) => {
                let mut asked = json!({ "sha": head.as_str() });
                if let Some(method) = merging.method {
                    asked["merge_method"] = json!(method);
                }
                match merging.title {
                    Some(Title::Change(title)) => {
                        asked["commit_title"] = json!(format!("{title} (#{number})"));
                    }
                    Some(Title::Given(title)) => asked["commit_title"] = json!(title),
                    None => {}
                }
                if let Some(message) = merging.message {
                    asked["commit_message"] = json!(message);
                }
                let merged = match self.transport.put(
                    &format!("repos/{}/{}/pulls/{number}/merge", at.owner, at.name),
                    &asked,
                ) {
                    Ok(merged) => merged,
                    Err(refused) => return self.merged_after_all(&at, number, head, refused),
                };
                if merged["merged"].as_bool() != Some(true) {
                    return Err(SourceError(format!(
                        "GitHub did not merge the pull request {number}: {}",
                        merged["message"].as_str().unwrap_or("it gave no reason")
                    )));
                }
                merged["sha"].clone()
            }
            Place::Commit(at, sha) => {
                if sha != *head {
                    return Err(SourceError(format!(
                        "{reference} names the commit {sha}, and the change that was judged is at {head}"
                    )));
                }
                let data = self.query(
                    DEFAULT_BRANCH,
                    json!({ "owner": at.owner, "name": at.name }),
                )?;
                let branch = data["repository"]["defaultBranchRef"]["name"]
                    .as_str()
                    .ok_or_else(|| {
                        SourceError(format!(
                            "{}/{} has no default branch to move to {head}",
                            at.owner, at.name
                        ))
                    })?;
                let moved = match self.transport.patch(
                    &format!(
                        "repos/{}/{}/git/refs/heads/{}",
                        at.owner,
                        at.name,
                        encoded(branch)
                    ),
                    &json!({ "sha": head.as_str(), "force": false }),
                ) {
                    Ok(moved) => moved,
                    Err(refused) => return self.moved_after_all(&at, head, refused),
                };
                moved["object"]["sha"].clone()
            }
        };
        landed
            .as_str()
            .and_then(|sha| Sha::parse(sha).ok())
            .ok_or_else(|| {
                SourceError(
                    "GitHub took the request and did not say which commit the change landed as; it may be landed all the same, and nothing was recorded on it"
                        .to_owned(),
                )
            })
    }
}

impl Github {
    fn merged_after_all(
        &self,
        at: &Repository,
        number: u64,
        head: &Sha,
        refused: SourceError,
    ) -> Result<Sha, SourceError> {
        let data = self
            .query(
                MERGED,
                json!({ "owner": at.owner, "name": at.name, "number": number }),
            )
            .map_err(|unread| {
                unknown(
                    &refused,
                    &format!("the pull request {number} is merged"),
                    &unread,
                )
            })?;
        let pull = &data["repository"]["pullRequest"];
        let merged_as = pull["mergeCommit"]["oid"]
            .as_str()
            .and_then(|sha| Sha::parse(sha).ok());
        match (
            pull["merged"].as_bool(),
            pull["headRefOid"].as_str(),
            merged_as,
        ) {
            (Some(true), Some(merged_head), Some(merged_as)) if merged_head == head.as_str() => {
                Ok(merged_as)
            }
            (Some(true), Some(merged_head), None) if merged_head == head.as_str() => {
                Err(SourceError(format!(
                    "{}; the pull request {number} is merged at {head}, and GitHub did not say which commit it landed as; nothing was recorded on it",
                    refused.0
                )))
            }
            (Some(true), Some(merged_head), _) => Err(SourceError(format!(
                "{}; the pull request {number} is merged, at {merged_head}, not at {head}, the head that was judged",
                refused.0
            ))),
            _ => Err(SourceError(format!(
                "{}; the pull request {number} is not merged",
                refused.0
            ))),
        }
    }

    fn moved_after_all(
        &self,
        at: &Repository,
        head: &Sha,
        refused: SourceError,
    ) -> Result<Sha, SourceError> {
        let data = self
            .query(
                DEFAULT_BRANCH,
                json!({ "owner": at.owner, "name": at.name }),
            )
            .map_err(|unread| unknown(&refused, "the default branch moved", &unread))?;
        let branch = &data["repository"]["defaultBranchRef"];
        match branch["target"]["oid"].as_str() {
            Some(at_now) if at_now == head.as_str() => Ok(head.clone()),
            Some(at_now) => Err(SourceError(format!(
                "{}; {} is at {at_now}, not at {head}",
                refused.0,
                branch["name"].as_str().unwrap_or("the default branch")
            ))),
            None => Err(unknown(
                &refused,
                "the default branch moved",
                &SourceError("GitHub did not say where it is".to_owned()),
            )),
        }
    }
}

fn unknown(refused: &SourceError, whether: &str, unread: &SourceError) -> SourceError {
    SourceError(format!(
        "{}; whether {whether} could not be read either ({}), so it may be landed: look before landing it again",
        refused.0, unread.0
    ))
}
