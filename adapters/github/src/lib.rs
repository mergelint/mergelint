mod pull;
mod transport;

pub use transport::Endpoints;

use mergelint_model::{Change, Sha};
use mergelint_ports::{ChangeSource, Merged, MergedSource, RecordWriter, SourceError};
use pull::read;
use serde_json::{Value, json};
use transport::{Cli, Http, Transport};

const HEAD: &str = "fragment head on Commit { comments(first: 100) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage } } statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } } pageInfo { hasNextPage } } } }";
const PULL: &str = "fragment pull on PullRequest { number headRefOid title body changedFiles author { login __typename } comments(first: 100, after: $comments) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } files(first: 100, after: $files) { nodes { path } pageInfo { hasNextPage endCursor } } commits(last: 1) { totalCount nodes { commit { ...head } } } }";
const ONE: &str = "query($owner: String!, $name: String!, $number: Int!, $comments: String, $files: String) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { ...pull } } }";
const LIST: &str = "query($owner: String!, $name: String!, $limit: Int!, $after: String, $comments: String, $files: String) { repository(owner: $owner, name: $name) { pullRequests(states: [MERGED], first: $limit, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) { nodes { ...pull } pageInfo { hasNextPage endCursor } } } }";
const MINIMIZE: &str = "mutation($id: ID!) { minimizeComment(input: {subjectId: $id, classifier: OUTDATED}) { minimizedComment { isMinimized } } }";
const BRANCH: &str = "query($owner: String!, $name: String!, $branch: String!, $after: String) { repository(owner: $owner, name: $name) { pullRequests(headRefName: $branch, first: 100, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) { nodes { number isCrossRepository headRefName } pageInfo { hasNextPage endCursor } } } }";
const COMMIT: &str = "query($owner: String!, $name: String!, $sha: GitObjectID!) { repository(owner: $owner, name: $name) { defaultBranchRef { name } object(oid: $sha) { ... on Commit { oid messageHeadline messageBody changedFilesIfAvailable author { name user { login __typename } } parents(first: 1) { nodes { oid } } associatedPullRequests(first: 10) { nodes { number headRefOid baseRefName isCrossRepository repository { nameWithOwner } } } ...head } } } }";

const PAGES: usize = 200;
const LISTED_AT_ONCE: usize = 25;
const FILES_AT_ONCE: usize = 100;
const FILE_PAGES: usize = 30;
const COMPARED_AT_MOST: usize = 300;
const BRANCH_PAGES: usize = 10;

pub fn repository_of(remote: &str) -> Option<(String, String)> {
    let trimmed = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    let (authority, path) = match trimmed.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => trimmed.split_once(':')?,
    };
    let host = authority.rsplit('@').next()?.split(':').next()?;
    let (owner, name) = path.split_once('/')?;
    let whole = !host.is_empty() && !owner.is_empty() && !name.is_empty() && !name.contains('/');
    whole.then(|| (host.to_owned(), format!("{owner}/{name}")))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Repository {
    owner: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Pull(Repository, u64),
    Commit(Repository, Sha),
}

#[derive(Debug)]
struct Since {
    files: Vec<Value>,
    base: Value,
    commits: u64,
}

#[derive(Debug)]
pub struct Github {
    transport: Box<dyn Transport>,
    repository: Option<Repository>,
    prefix: String,
    writers: Vec<String>,
}

fn named(repository: Option<&str>) -> Result<Option<Repository>, SourceError> {
    let Some(repository) = repository else {
        return Ok(None);
    };
    repository
        .split_once('/')
        .filter(|(owner, name)| !owner.is_empty() && !name.is_empty() && !name.contains('/'))
        .map(|(owner, name)| {
            Some(Repository {
                owner: owner.to_owned(),
                name: name.to_owned(),
            })
        })
        .ok_or_else(|| SourceError(format!("{repository} is not owner/name")))
}

impl Github {
    pub fn with_token(
        endpoints: Endpoints,
        token: &str,
        repository: Option<&str>,
        prefix: &str,
        writers: &[String],
    ) -> Result<Self, SourceError> {
        Ok(Self {
            transport: Box::new(Http::new(endpoints, token)),
            repository: named(repository)?,
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
        })
    }

    pub fn with_cli(
        program: &str,
        hostname: Option<&str>,
        repository: Option<&str>,
        prefix: &str,
        writers: &[String],
    ) -> Result<Self, SourceError> {
        Ok(Self {
            transport: Box::new(Cli::new(program, hostname)),
            repository: named(repository)?,
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
        })
    }

    fn query(&self, query: &str, variables: Value) -> Result<Value, SourceError> {
        let reply = self
            .transport
            .graphql(&json!({ "query": query, "variables": variables }))?;
        match reply["errors"][0]["message"].as_str() {
            Some(message) => Err(SourceError(format!("GitHub refused the query: {message}"))),
            None => Ok(reply["data"].clone()),
        }
    }

    fn here(&self) -> Result<Repository, SourceError> {
        self.repository.clone().ok_or_else(|| {
            SourceError(
                "mergelint cannot tell which repository this is; set GITHUB_REPOSITORY to owner/name, add an origin remote, or name the change by its URL"
                    .to_owned(),
            )
        })
    }

    fn place(&self, reference: &str) -> Result<Place, SourceError> {
        if let Ok(sha) = Sha::parse(reference) {
            return Ok(Place::Commit(self.here()?, sha));
        }
        let plain = reference.strip_prefix('#').unwrap_or(reference);
        if let Ok(number) = plain.parse() {
            return Ok(Place::Pull(self.here()?, number));
        }
        if let Some(place) = linked(reference) {
            return Ok(place);
        }
        if !branch_like(reference) {
            return Err(SourceError(format!(
                "\"{reference}\" names no change: it is not a pull request number, a full commit hash or a URL, and it cannot be the name of a branch"
            )));
        }
        let here = self.here()?;
        let mut after = Value::Null;
        for _ in 0..BRANCH_PAGES {
            let data = self.query(
                BRANCH,
                json!({
                    "owner": here.owner,
                    "name": here.name,
                    "branch": reference,
                    "after": after
                }),
            )?;
            let pulls = &data["repository"]["pullRequests"];
            let opened = pulls["nodes"]
                .as_array()
                .ok_or_else(|| SourceError("GitHub gave no pull requests".to_owned()))?;
            let own = opened
                .iter()
                .find(|pull| {
                    pull["isCrossRepository"].as_bool() == Some(false)
                        && pull["headRefName"].as_str() == Some(reference)
                })
                .and_then(|pull| pull["number"].as_u64());
            if let Some(number) = own {
                return Ok(Place::Pull(here, number));
            }
            if pulls["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
                let hashlike =
                    reference.len() >= 7 && reference.bytes().all(|byte| byte.is_ascii_hexdigit());
                return Err(SourceError(format!(
                    "{reference} is not a pull request number, a full commit hash or a URL, and no pull request in {}/{} was opened from a branch of that name in the repository itself{}",
                    here.owner,
                    here.name,
                    if hashlike {
                        "; a commit is named by its full hash, in lower case"
                    } else {
                        ""
                    }
                )));
            }
            after = pulls["pageInfo"]["endCursor"].clone();
        }
        Err(SourceError(format!(
            "more than {} pull requests were opened under the branch name {reference}, none of the newest from the repository itself; name the pull request by its number",
            BRANCH_PAGES * 100
        )))
    }

    fn pull(&self, at: &Repository, number: u64) -> Result<Value, SourceError> {
        let mut comments = Value::Null;
        let mut files = Value::Null;
        let mut whole: Option<Value> = None;
        for _ in 0..PAGES {
            let data = self.query(
                &format!("{ONE} {PULL} {HEAD}"),
                json!({
                    "owner": at.owner,
                    "name": at.name,
                    "number": number,
                    "comments": comments,
                    "files": files
                }),
            )?;
            let node = &data["repository"]["pullRequest"];
            if node.is_null() {
                return Err(SourceError(format!(
                    "there is no pull request {number} in {}/{}",
                    at.owner, at.name
                )));
            }
            let page = shaped(node)?;
            let gathered = match whole.take() {
                None => page,
                Some(mut gathered) => {
                    for connection in ["comments", "files"] {
                        let more = page[connection].as_array().cloned().unwrap_or_default();
                        if let Some(all) = gathered[connection].as_array_mut() {
                            all.extend(more);
                        }
                    }
                    gathered
                }
            };
            if !partial(node) {
                return Ok(in_order(gathered));
            }
            whole = Some(gathered);
            if let Some(cursor) = node["comments"]["pageInfo"]["endCursor"].as_str() {
                comments = json!(cursor);
            }
            if let Some(cursor) = node["files"]["pageInfo"]["endCursor"].as_str() {
                files = json!(cursor);
            }
        }
        Err(SourceError(format!(
            "the pull request {number} has more comments or files than can be read"
        )))
    }

    fn commit(&self, at: &Repository, sha: &Sha) -> Result<Value, SourceError> {
        let data = self.query(
            &format!("{COMMIT} {HEAD}"),
            json!({ "owner": at.owner, "name": at.name, "sha": sha.as_str() }),
        )?;
        let object = &data["repository"]["object"];
        if object["oid"].as_str() != Some(sha.as_str()) {
            return Err(SourceError(format!(
                "there is no commit {sha} in {}/{}; push it first",
                at.owner, at.name
            )));
        }
        let here = format!("{}/{}", at.owner, at.name);
        let default = data["repository"]["defaultBranchRef"]["name"].as_str();
        let heading = object["associatedPullRequests"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|pull| {
                pull["headRefOid"].as_str() == Some(sha.as_str())
                    && pull["isCrossRepository"].as_bool() == Some(false)
                    && default.is_some()
                    && pull["baseRefName"].as_str() == default
                    && pull["repository"]["nameWithOwner"]
                        .as_str()
                        .is_some_and(|name| name.eq_ignore_ascii_case(&here))
            })
            .and_then(|pull| pull["number"].as_u64());
        if let Some(number) = heading {
            return self.pull(at, number);
        }
        let since = match self.since_default(at, sha, &data)? {
            Some(since) => since,
            None => Since {
                files: self.files_of(at, sha)?,
                base: object["parents"]["nodes"][0]["oid"].clone(),
                commits: 1,
            },
        };
        let files = since.files;
        let author = &object["author"];
        let login = author["user"]["login"]
            .as_str()
            .or_else(|| author["name"].as_str())
            .unwrap_or("ghost");
        let (comments, checks) = head_of(object)?;
        Ok(json!({
            "headRefOid": object["oid"],
            "title": object["messageHeadline"],
            "body": object["messageBody"],
            "changedFiles": if since.commits > 1 {
                files.len() as u64
            } else {
                object["changedFilesIfAvailable"]
                    .as_u64()
                    .unwrap_or(files.len() as u64)
            },
            "author": {
                "login": login,
                "is_bot": author["user"]["__typename"].as_str() == Some("Bot")
            },
            "comments": comments,
            "files": files,
            "base": since.base,
            "commits": since.commits,
            "statusCheckRollup": checks
        }))
    }

    fn files_of(&self, at: &Repository, sha: &Sha) -> Result<Vec<Value>, SourceError> {
        let mut files = Vec::new();
        for page in 1..=FILE_PAGES {
            let listed = self.transport.get(&format!(
                "repos/{}/{}/commits/{sha}?per_page={FILES_AT_ONCE}&page={page}",
                at.owner, at.name
            ))?;
            let names: Vec<Value> = listed["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|file| json!({ "path": file["filename"] }))
                .collect();
            let last = names.len() < FILES_AT_ONCE;
            files.extend(names);
            if last {
                return Ok(files);
            }
        }
        Err(SourceError(format!(
            "the commit {sha} changes more files than GitHub lists; it cannot be judged from part of its files"
        )))
    }

    fn since_default(
        &self,
        at: &Repository,
        sha: &Sha,
        data: &Value,
    ) -> Result<Option<Since>, SourceError> {
        let Some(default) = data["repository"]["defaultBranchRef"]["name"].as_str() else {
            return Ok(None);
        };
        let compared = match self.transport.get(&format!(
            "repos/{}/{}/compare/{}...{sha}?per_page=1&page=1",
            at.owner,
            at.name,
            encoded(default)
        )) {
            Ok(compared) => compared,
            Err(error) if error.0.contains("No common ancestor") => return Ok(None),
            Err(error) => return Err(error),
        };
        let shapeless = || {
            SourceError(format!(
                "GitHub's comparison of {default} with {sha} is not in a shape mergelint knows; the commit cannot be judged"
            ))
        };
        let ahead = compared["ahead_by"].as_u64().ok_or_else(shapeless)?;
        if ahead < 2 {
            return Ok(None);
        }
        let files: Vec<Value> = compared["files"]
            .as_array()
            .ok_or_else(shapeless)?
            .iter()
            .map(|file| json!({ "path": file["filename"] }))
            .collect();
        if files.len() >= COMPARED_AT_MOST {
            return Err(SourceError(format!(
                "the {ahead} commits up to {sha} change {COMPARED_AT_MOST} files or more, which is as many as GitHub lists between two commits; open a pull request to have all of them judged"
            )));
        }
        Ok(Some(Since {
            files,
            base: compared["merge_base_commit"]["sha"].clone(),
            commits: ahead,
        }))
    }
}

fn branch_like(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.bytes().any(|byte| {
            byte.is_ascii_whitespace()
                || byte.is_ascii_control()
                || matches!(byte, b':' | b'?' | b'*' | b'[' | b'\\' | b'^' | b'~')
        })
}

fn encoded(name: &str) -> String {
    let mut text = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            text.push(char::from(byte));
        } else {
            text.push_str(&format!("%{byte:02X}"));
        }
    }
    text
}

fn linked(reference: &str) -> Option<Place> {
    let address = reference.split(['#', '?']).next()?;
    let mut parts = address.split_once("://")?.1.split('/');
    let (_, owner, name, kind, which) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let repository = Repository {
        owner: owner.to_owned(),
        name: name.to_owned(),
    };
    match kind {
        "pull" => Some(Place::Pull(repository, which.parse().ok()?)),
        "commit" => Some(Place::Commit(repository, Sha::parse(which).ok()?)),
        _ => None,
    }
}

fn partial(node: &Value) -> bool {
    ["comments", "files"]
        .iter()
        .any(|connection| node[*connection]["pageInfo"]["hasNextPage"].as_bool() == Some(true))
}

fn comment(node: &Value) -> Value {
    let retirable = node["isMinimized"].as_bool() == Some(false)
        && node["viewerCanMinimize"].as_bool() == Some(true);
    json!({
        "id": if retirable { node["id"].clone() } else { Value::Null },
        "author": { "login": node["author"]["login"].as_str().unwrap_or("ghost") },
        "authorAssociation": node["authorAssociation"],
        "body": node["body"],
        "createdAt": node["createdAt"]
    })
}

fn nodes(connection: &Value) -> Vec<Value> {
    connection["nodes"].as_array().cloned().unwrap_or_default()
}

fn head_of(commit: &Value) -> Result<(Vec<Value>, Vec<Value>), SourceError> {
    let checks = &commit["statusCheckRollup"]["contexts"];
    if checks["pageInfo"]["hasNextPage"].as_bool() == Some(true) {
        return Err(SourceError(
            "the head has more than 100 CI checks; it cannot be judged from part of them"
                .to_owned(),
        ));
    }
    if commit["comments"]["pageInfo"]["hasNextPage"].as_bool() == Some(true) {
        return Err(SourceError(
            "the head commit has more than 100 comments; it cannot be judged from part of them"
                .to_owned(),
        ));
    }
    let comments = nodes(&commit["comments"]).iter().map(comment).collect();
    Ok((comments, nodes(checks)))
}

fn shaped(node: &Value) -> Result<Value, SourceError> {
    let (on_commit, checks) = head_of(&node["commits"]["nodes"][0]["commit"])?;
    let comments: Vec<Value> = nodes(&node["comments"]).iter().map(comment).collect();
    Ok(json!({
        "headRefOid": node["headRefOid"],
        "title": node["title"],
        "body": node["body"],
        "changedFiles": node["changedFiles"],
        "author": {
            "login": node["author"]["login"].as_str().unwrap_or("ghost"),
            "is_bot": node["author"]["__typename"].as_str() == Some("Bot")
        },
        "comments": comments,
        "commits": node["commits"]["totalCount"],
        "onCommit": on_commit,
        "files": nodes(&node["files"]),
        "statusCheckRollup": checks
    }))
}

fn in_order(mut pull: Value) -> Value {
    let mut all = pull["comments"].as_array().cloned().unwrap_or_default();
    all.extend(pull["onCommit"].as_array().cloned().unwrap_or_default());
    all.sort_by(|left, right| {
        let at = |comment: &Value| comment["createdAt"].as_str().unwrap_or_default().to_owned();
        at(left).cmp(&at(right))
    });
    pull["comments"] = Value::Array(all);
    pull
}

impl ChangeSource for Github {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        let pull = match self.place(reference)? {
            Place::Pull(at, number) => self.pull(&at, number)?,
            Place::Commit(at, sha) => self.commit(&at, &sha)?,
        };
        read(&pull, reference, &self.prefix, &self.writers)
    }
}

impl MergedSource for Github {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        let here = self.here()?;
        let mut found = Vec::new();
        let mut after = Value::Null;
        while found.len() < limit {
            let data = self.query(
                &format!("{LIST} {PULL} {HEAD}"),
                json!({
                    "owner": here.owner,
                    "name": here.name,
                    "limit": (limit - found.len()).min(LISTED_AT_ONCE),
                    "after": after,
                    "comments": null,
                    "files": null
                }),
            )?;
            let pulls = &data["repository"]["pullRequests"];
            let listed = pulls["nodes"]
                .as_array()
                .ok_or_else(|| SourceError("GitHub gave no pull requests".to_owned()))?;
            for node in listed {
                let number = node["number"].as_u64().unwrap_or_default();
                let reference = format!("#{number}");
                let pull = if partial(node) {
                    self.pull(&here, number)
                } else {
                    shaped(node).map(in_order)
                };
                found.push(Merged {
                    title: node["title"].as_str().unwrap_or_default().to_owned(),
                    change: pull
                        .and_then(|pull| read(&pull, &reference, &self.prefix, &self.writers)),
                    reference,
                });
            }
            if listed.is_empty() || pulls["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
                break;
            }
            after = pulls["pageInfo"]["endCursor"].clone();
        }
        Ok(found)
    }
}

impl Github {
    fn comments_of(&self, reference: &str) -> Result<(String, String), SourceError> {
        Ok(match self.place(reference)? {
            Place::Pull(at, number) => (
                format!("repos/{}/{}/issues/{number}/comments", at.owner, at.name),
                format!("repos/{}/{}/issues/comments", at.owner, at.name),
            ),
            Place::Commit(at, sha) => (
                format!("repos/{}/{}/commits/{sha}/comments", at.owner, at.name),
                format!("repos/{}/{}/comments", at.owner, at.name),
            ),
        })
    }
}

impl RecordWriter for Github {
    fn write(&self, reference: &str, comment: &str) -> Result<Option<String>, SourceError> {
        let (all, _) = self.comments_of(reference)?;
        let written = self.transport.post(&all, &json!({ "body": comment }))?;
        Ok(written["id"].as_u64().map(|id| id.to_string()))
    }

    fn amend(&self, reference: &str, written: &str, comment: &str) -> Result<(), SourceError> {
        let (_, one) = self.comments_of(reference)?;
        self.transport
            .patch(&format!("{one}/{written}"), &json!({ "body": comment }))
            .map(|_| ())
    }

    fn retire(&self, comments: &[String]) -> Result<(), SourceError> {
        let mut first = Ok(());
        for comment in comments {
            if let Err(error) = self.query(MINIMIZE, json!({ "id": comment })) {
                first = first.and(Err(error));
            }
        }
        first
    }
}
