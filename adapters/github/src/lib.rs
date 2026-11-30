mod landed;
mod pull;
mod transport;

pub use transport::Endpoints;

use landed::{LOOKED_AT_ONCE, each};
use mergelint_model::{Change, Delta, REPLACED_AT_MOST, Sha};
use mergelint_ports::{
    ChangeSource, Lander, Merged, MergedSource, Merging, RecordWriter, RulesSource, SourceError,
};
use pull::{read, replaced};
use serde_json::{Value, json};
use transport::{Cli, Http, Transport};

const HEAD: &str = "fragment head on Commit { comments(first: 100) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } } pageInfo { hasNextPage endCursor } } } }";
const MORE_OF_HEAD: &str = "query($owner: String!, $name: String!, $sha: GitObjectID!, $comments: String, $checks: String, $withComments: Boolean!, $withChecks: Boolean!) { repository(owner: $owner, name: $name) { object(oid: $sha) { ... on Commit { comments(first: 100, after: $comments) @include(if: $withComments) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } statusCheckRollup @include(if: $withChecks) { contexts(first: 100, after: $checks) { nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } } pageInfo { hasNextPage endCursor } } } } } } }";
const PULL: &str = "fragment pull on PullRequest { number headRefOid title body changedFiles isDraft baseRefName baseRepository { defaultBranchRef { name } } labels(first: 100) { totalCount nodes { name } } author { login __typename } comments(first: 100, after: $comments) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } files(first: 100, after: $files) { nodes { path changeType } pageInfo { hasNextPage endCursor } } commits(last: 1) { totalCount nodes { commit { ...head } } } }";
const ONE: &str = "query($owner: String!, $name: String!, $number: Int!, $comments: String, $files: String) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { ...pull } } }";
const MINIMIZE: &str = "mutation($id: ID!) { minimizeComment(input: {subjectId: $id, classifier: OUTDATED}) { minimizedComment { isMinimized } } }";
const BRANCH: &str = "query($owner: String!, $name: String!, $branch: String!, $after: String) { repository(owner: $owner, name: $name) { pullRequests(headRefName: $branch, first: 100, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) { nodes { number isCrossRepository headRefName } pageInfo { hasNextPage endCursor } } } }";
const BEFORE: &str = "fragment before on Commit { oid comments(first: 100) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } }";
const OWN: &str = "fragment own on Commit { oid messageHeadline messageBody changedFilesIfAvailable author { name user { login __typename } } parents(first: 1) { nodes { oid } } ...head }";
const RULES: &str = "query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { object(expression: \"HEAD:mergelint.toml\") { ... on Blob { text isTruncated isBinary } } } }";
const COMMIT: &str = "query($owner: String!, $name: String!, $sha: GitObjectID!) { repository(owner: $owner, name: $name) { defaultBranchRef { name } object(oid: $sha) { ... on Commit { associatedPullRequests(first: 10) { nodes { number headRefOid baseRefName isCrossRepository repository { nameWithOwner } } } ...own } } } }";

const PAGES: usize = 200;
const PUBLIC_HOST: &str = "github.com";
const FILES_AT_ONCE: usize = 100;
const FILE_PAGES: usize = 30;
const COMPARED_AT_MOST: usize = 300;
const BRANCH_PAGES: usize = 10;
const BEFORE_AT_MOST: usize = 100;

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

#[derive(Debug, Clone)]
struct Head {
    comments: Vec<Value>,
    checks: Vec<Value>,
}

#[derive(Debug)]
struct Since {
    files: Vec<Value>,
    base: Value,
    commits: u64,
    before: Vec<Sha>,
}

#[derive(Debug)]
pub struct Github {
    transport: Box<dyn Transport>,
    repository: Option<Repository>,
    host: String,
    prefix: String,
    writers: Vec<String>,
    builds_on_verdicts: bool,
    carries: bool,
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
            host: PUBLIC_HOST.to_owned(),
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
            builds_on_verdicts: false,
            carries: false,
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
            host: PUBLIC_HOST.to_owned(),
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
            builds_on_verdicts: false,
            carries: false,
        })
    }

    pub fn carrying(mut self, carries: bool) -> Self {
        self.carries = carries;
        self
    }

    pub fn building_on_verdicts(mut self, builds: bool) -> Self {
        self.builds_on_verdicts = builds;
        self
    }

    pub fn on(mut self, host: &str) -> Self {
        self.host = host.to_owned();
        self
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
        if let Some((_, place)) = linked(reference) {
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
            let gathered = match whole.take() {
                None => shaped(node, self.head_of_pull(at, node)?),
                Some(mut gathered) => {
                    let page = [
                        ("comments", said(&node["comments"])),
                        ("files", nodes(&node["files"])),
                    ];
                    for (connection, more) in page {
                        if let Some(all) = gathered[connection].as_array_mut() {
                            all.extend(more);
                        }
                    }
                    gathered
                }
            };
            if !partial(node) {
                return self.with_old_paths(at, number, in_order(gathered));
            }
            whole = Some(gathered);
            for connection in ["comments", "files"] {
                continued(&node[connection], connection)?;
            }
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
            &format!("{COMMIT} {OWN} {HEAD}"),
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
                before: Vec::new(),
            },
        };
        let head = self.head(at, sha.as_str(), object)?;
        let head = self.with_what_was_said_before(at, sha, head, &since.before)?;
        let head = self.with_replaced(at, sha, head)?;
        Ok(commit_sheet(object, head, since))
    }

    pub(crate) fn with_replaced(
        &self,
        at: &Repository,
        sha: &Sha,
        mut head: Head,
    ) -> Result<Head, SourceError> {
        if !self.carries {
            return Ok(head);
        }
        let mut followed = vec![sha.clone()];
        let mut newest = head.comments.clone();
        while followed.len() <= REPLACED_AT_MOST {
            let Some(last) = followed.last() else {
                break;
            };
            let Some(earlier) = replaced(&newest, last, &self.prefix, &self.writers)? else {
                break;
            };
            if followed.contains(&earlier) {
                break;
            }
            let Some(there) = self.said_on_replaced(at, &earlier)? else {
                break;
            };
            head.comments.extend(there.iter().cloned());
            newest = there;
            followed.push(earlier);
        }
        head.comments = as_written(head.comments);
        Ok(head)
    }

    fn said_on_replaced(
        &self,
        at: &Repository,
        earlier: &Sha,
    ) -> Result<Option<Vec<Value>>, SourceError> {
        let data = self.query(
            &format!("{COMMIT} {OWN} {HEAD}"),
            json!({ "owner": at.owner, "name": at.name, "sha": earlier.as_str() }),
        )?;
        let object = &data["repository"]["object"];
        if object["oid"].as_str() != Some(earlier.as_str()) {
            return Ok(None);
        }
        let before = match data["repository"]["defaultBranchRef"]["name"].as_str() {
            Some(default) if self.builds_on_verdicts => {
                let compared = self.compared(at, default, earlier, BEFORE_AT_MOST)?;
                grew_from(&compared, earlier, ahead_in(&compared, default, earlier)?)
            }
            _ => Vec::new(),
        };
        let mut there = self.head(at, earlier.as_str(), object)?;
        for comment in &mut there.comments {
            comment["id"] = Value::Null;
            comment["on"] = json!(earlier.as_str());
        }
        let there = self.with_what_was_said_before(at, earlier, there, &before)?;
        Ok(Some(there.comments))
    }

    fn listed_between(&self) -> usize {
        if self.builds_on_verdicts {
            BEFORE_AT_MOST
        } else {
            1
        }
    }

    fn with_what_was_said_before(
        &self,
        at: &Repository,
        sha: &Sha,
        mut head: Head,
        before: &[Sha],
    ) -> Result<Head, SourceError> {
        if self.builds_on_verdicts {
            let mut comments = self.said_before(at, sha, before)?;
            comments.append(&mut head.comments);
            head.comments = as_written(comments);
        }
        Ok(head)
    }

    fn said_before(
        &self,
        at: &Repository,
        head: &Sha,
        before: &[Sha],
    ) -> Result<Vec<Value>, SourceError> {
        let mut said = Vec::new();
        for shas in before.chunks(LOOKED_AT_ONCE) {
            let data = self.query(
                &format!(
                    "query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{{} }} }} {BEFORE}",
                    each(shas, "before")
                ),
                json!({ "owner": at.owner, "name": at.name }),
            )?;
            for (index, sha) in shas.iter().enumerate() {
                let commit = &data["repository"][format!("c{index}")];
                if commit["oid"].as_str() != Some(sha.as_str()) {
                    return Err(SourceError(format!(
                        "GitHub's answer about {sha}, a commit {head} grew from, is not in a shape mergelint knows; the change cannot be judged from part of its records"
                    )));
                }
                for mut comment in self.head(at, sha.as_str(), commit)?.comments {
                    comment["id"] = Value::Null;
                    comment["on"] = json!(sha.as_str());
                    said.push(comment);
                }
            }
        }
        Ok(said)
    }

    fn head(&self, at: &Repository, sha: &str, commit: &Value) -> Result<Head, SourceError> {
        let contexts = |commit: &Value| commit["statusCheckRollup"]["contexts"].clone();
        let mut comments = said(&commit["comments"]);
        let mut checks = nodes(&contexts(commit));
        let mut further = (
            continued(&commit["comments"], "comments")?,
            continued(&contexts(commit), "CI checks")?,
        );
        for _ in 0..PAGES {
            if further.0.is_none() && further.1.is_none() {
                return Ok(Head { comments, checks });
            }
            let data = self.query(
                MORE_OF_HEAD,
                json!({
                    "owner": at.owner,
                    "name": at.name,
                    "sha": sha,
                    "comments": further.0,
                    "checks": further.1,
                    "withComments": further.0.is_some(),
                    "withChecks": further.1.is_some()
                }),
            )?;
            let page = &data["repository"]["object"];
            if further.0.is_some() {
                comments.extend(said(listed(&page["comments"], sha)?));
                further.0 = continued(&page["comments"], "comments")?;
            }
            if further.1.is_some() {
                let contexts = contexts(page);
                checks.extend(nodes(listed(&contexts, sha)?));
                further.1 = continued(&contexts, "CI checks")?;
            }
        }
        Err(SourceError(format!(
            "the head {sha} has more comments or CI checks than can be read"
        )))
    }

    fn with_old_paths(
        &self,
        at: &Repository,
        number: u64,
        mut pull: Value,
    ) -> Result<Value, SourceError> {
        let renamed = |file: &Value| file["changeType"].as_str() == Some("RENAMED");
        if !pull["files"]
            .as_array()
            .is_some_and(|files| files.iter().any(renamed))
        {
            return Ok(pull);
        }
        let partly = || {
            SourceError(format!(
                "the pull request {number} renames files and GitHub does not say from what; it cannot be judged from part of its paths"
            ))
        };
        let mut moved: Vec<(String, String)> = Vec::new();
        let mut whole = false;
        for page in 1..=FILE_PAGES {
            let listed = self.transport.get(&format!(
                "repos/{}/{}/pulls/{number}/files?per_page={FILES_AT_ONCE}&page={page}",
                at.owner, at.name
            ))?;
            let files = listed.as_array().ok_or_else(partly)?;
            for file in files {
                if let (Some(now), Some(before)) = (
                    file["filename"].as_str(),
                    file["previous_filename"].as_str(),
                ) {
                    moved.push((now.to_owned(), before.to_owned()));
                }
            }
            if files.len() < FILES_AT_ONCE {
                whole = true;
                break;
            }
        }
        if !whole {
            return Err(partly());
        }
        for file in pull["files"].as_array_mut().into_iter().flatten() {
            if renamed(file) {
                let before = moved
                    .iter()
                    .find(|(now, _)| file["path"].as_str() == Some(now.as_str()))
                    .map(|(_, before)| before.clone())
                    .ok_or_else(partly)?;
                file["previous"] = json!(before);
            }
        }
        Ok(pull)
    }

    fn head_of_pull(&self, at: &Repository, node: &Value) -> Result<Head, SourceError> {
        self.head(
            at,
            node["headRefOid"].as_str().unwrap_or_default(),
            &node["commits"]["nodes"][0]["commit"],
        )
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
                .ok_or_else(|| {
                    SourceError(format!(
                        "GitHub's list of the files of the commit {sha} is not in a shape mergelint knows; it cannot be judged from part of its files"
                    ))
                })?
                .iter()
                .map(listed_file)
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
        let compared = match self.compared(at, default, sha, self.listed_between()) {
            Ok(compared) => compared,
            Err(error) if error.0.contains("No common ancestor") => return Ok(None),
            Err(error) => return Err(error),
        };
        if ahead_in(&compared, default, sha)? < 2 {
            return Ok(None);
        }
        between(&compared, default, sha).map(Some)
    }

    fn compared(
        &self,
        at: &Repository,
        base: &str,
        sha: &Sha,
        listed: usize,
    ) -> Result<Value, SourceError> {
        self.transport.get(&format!(
            "repos/{}/{}/compare/{}...{sha}?per_page={listed}&page=1",
            at.owner,
            at.name,
            encoded(base)
        ))
    }
}

fn shapeless(base: &str, sha: &Sha) -> SourceError {
    SourceError(format!(
        "GitHub's comparison of {base} with {sha} is not in a shape mergelint knows; the commit cannot be judged"
    ))
}

fn ahead_in(compared: &Value, base: &str, sha: &Sha) -> Result<u64, SourceError> {
    compared["ahead_by"]
        .as_u64()
        .ok_or_else(|| shapeless(base, sha))
}

fn between(compared: &Value, base: &str, sha: &Sha) -> Result<Since, SourceError> {
    let ahead = ahead_in(compared, base, sha)?;
    let files: Vec<Value> = compared["files"]
        .as_array()
        .ok_or_else(|| shapeless(base, sha))?
        .iter()
        .map(listed_file)
        .collect();
    if files.len() >= COMPARED_AT_MOST {
        return Err(SourceError(format!(
            "the {ahead} commits up to {sha} change {COMPARED_AT_MOST} files or more, which is as many as GitHub lists between two commits; open a pull request to have all of them judged"
        )));
    }
    Ok(Since {
        files,
        base: compared["merge_base_commit"]["sha"].clone(),
        commits: ahead,
        before: grew_from(compared, sha, ahead),
    })
}

fn grew_from(compared: &Value, sha: &Sha, ahead: u64) -> Vec<Sha> {
    let mut before: Vec<Sha> = compared["commits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|commit| commit["sha"].as_str())
        .filter_map(|listed| Sha::parse(listed).ok())
        .collect();
    if before.len() as u64 != ahead || before.pop().as_ref() != Some(sha) {
        before.clear();
    }
    before
}

fn commit_sheet(object: &Value, head: Head, since: Since) -> Value {
    let files = since.files;
    let author = &object["author"];
    let login = author["user"]["login"]
        .as_str()
        .or_else(|| author["name"].as_str())
        .unwrap_or("ghost");
    json!({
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
        "comments": head.comments,
        "files": files,
        "base": since.base,
        "commits": since.commits,
        "statusCheckRollup": head.checks,
        "isDraft": false,
        "labels": [],
        "labelsTotal": 0
    })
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

fn linked(reference: &str) -> Option<(String, Place)> {
    let address = reference.split(['#', '?']).next()?;
    let mut parts = address.split_once("://")?.1.split('/');
    let (host, owner, name, kind, which) = (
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
    let place = match kind {
        "pull" => Place::Pull(repository, which.parse().ok()?),
        "commit" => Place::Commit(repository, Sha::parse(which).ok()?),
        _ => return None,
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    Some((host.to_owned(), place))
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

fn listed_file(file: &Value) -> Value {
    let moved_from = match file["status"].as_str() {
        Some("renamed") => file["previous_filename"].clone(),
        _ => Value::Null,
    };
    json!({ "path": file["filename"], "previous": moved_from })
}

fn said(connection: &Value) -> Vec<Value> {
    nodes(connection).iter().map(comment).collect()
}

fn listed<'a>(connection: &'a Value, sha: &str) -> Result<&'a Value, SourceError> {
    if connection["nodes"].is_array() {
        Ok(connection)
    } else {
        Err(SourceError(format!(
            "GitHub's answer about the rest of the head {sha} is not in a shape mergelint knows; it cannot be judged from part of its comments or CI checks"
        )))
    }
}

fn continued(connection: &Value, what: &str) -> Result<Option<String>, SourceError> {
    let page = &connection["pageInfo"];
    if page["hasNextPage"].as_bool() != Some(true) {
        return Ok(None);
    }
    page["endCursor"]
        .as_str()
        .map(|cursor| Some(cursor.to_owned()))
        .ok_or_else(|| {
            SourceError(format!(
                "GitHub says there are more {what} and not where they go on; the change cannot be judged from part of them"
            ))
        })
}

fn shaped(node: &Value, head: Head) -> Value {
    let comments = said(&node["comments"]);
    json!({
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
        "onCommit": head.comments,
        "files": nodes(&node["files"]),
        "statusCheckRollup": head.checks,
        "isDraft": node["isDraft"],
        "baseRefName": node["baseRefName"],
        "defaultBranch": node["baseRepository"]["defaultBranchRef"]["name"],
        "labels": nodes(&node["labels"])
            .iter()
            .map(|label| label["name"].clone())
            .collect::<Vec<Value>>(),
        "labelsTotal": node["labels"]["totalCount"]
    })
}

fn as_written(mut comments: Vec<Value>) -> Vec<Value> {
    comments.sort_by(|left, right| {
        let at = |comment: &Value| comment["createdAt"].as_str().unwrap_or_default().to_owned();
        at(left).cmp(&at(right))
    });
    comments
}

fn in_order(mut pull: Value) -> Value {
    let mut all = pull["comments"].as_array().cloned().unwrap_or_default();
    all.extend(pull["onCommit"].as_array().cloned().unwrap_or_default());
    pull["comments"] = Value::Array(as_written(all));
    pull
}

impl RulesSource for Github {
    fn rules(&self) -> Result<Option<String>, SourceError> {
        let at = self.here().map_err(|_| {
            SourceError(
                "mergelint cannot tell which repository this is, so it cannot read the rules on its default branch; set GITHUB_REPOSITORY to owner/name or add an origin remote"
                    .to_owned(),
            )
        })?;
        let data = self.query(RULES, json!({ "owner": at.owner, "name": at.name }))?;
        if data["repository"].is_null() {
            return Err(SourceError(format!(
                "GitHub does not show the repository {}/{}",
                at.owner, at.name
            )));
        }
        let file = &data["repository"]["object"];
        if file.is_null() {
            return Ok(None);
        }
        match (
            file["text"].as_str(),
            file["isTruncated"].as_bool(),
            file["isBinary"].as_bool(),
        ) {
            (Some(text), Some(false), Some(false)) => Ok(Some(text.to_owned())),
            _ => Err(SourceError(format!(
                "GitHub did not give the whole of mergelint.toml on the default branch of {}/{} as text; the rules cannot be read from part of it",
                at.owner, at.name
            ))),
        }
    }
}

impl ChangeSource for Github {
    fn base(&self, reference: &str, change: &Change) -> Option<Sha> {
        if let Some(base) = change.span.as_ref().and_then(|span| span.base.clone()) {
            return Some(base);
        }
        let Ok(Place::Pull(at, number)) = self.place(reference) else {
            return None;
        };
        let pull = self
            .transport
            .get(&format!("repos/{}/{}/pulls/{number}", at.owner, at.name))
            .ok()?;
        let compared = self
            .compared(&at, pull["base"]["ref"].as_str()?, &change.head, 1)
            .ok()?;
        Sha::parse(compared["merge_base_commit"]["sha"].as_str()?).ok()
    }

    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        let pull = match self.place(reference)? {
            Place::Pull(at, number) => self.pull(&at, number)?,
            Place::Commit(at, sha) => self.commit(&at, &sha)?,
        };
        read(&pull, reference, &self.prefix, &self.writers)
    }

    fn since(
        &self,
        reference: &str,
        change: &Change,
        earlier: &Sha,
    ) -> Result<Option<Delta>, SourceError> {
        let (Place::Pull(at, _) | Place::Commit(at, _)) = self.place(reference)?;
        let compared = match self.compared(&at, earlier.as_str(), &change.head, 1) {
            Ok(compared) => compared,
            Err(error) if error.0.contains("(HTTP 404)") => return Ok(None),
            Err(error) => return Err(error),
        };
        match compared["status"].as_str() {
            Some("ahead") => {}
            Some(_) => return Ok(None),
            None => return Err(shapeless(earlier.as_str(), &change.head)),
        }
        let too_many_to_list = compared["files"]
            .as_array()
            .is_some_and(|files| files.len() >= COMPARED_AT_MOST);
        if too_many_to_list {
            return Ok(None);
        }
        let between = between(&compared, earlier.as_str(), &change.head)?;
        let mut paths: Vec<String> = Vec::new();
        for file in &between.files {
            for name in [&file["path"], &file["previous"]] {
                if let Some(path) = name
                    .as_str()
                    .filter(|path| !paths.iter().any(|known| known == path))
                {
                    paths.push(path.to_owned());
                }
            }
        }
        Ok(Some(Delta {
            after: earlier.clone(),
            paths,
            commits: between.commits,
        }))
    }
}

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

    fn land(&self, reference: &str, head: &Sha, merging: &Merging<'_>) -> Result<Sha, SourceError> {
        self.admits(reference)?;
        let landed = match self.place(reference)? {
            Place::Pull(at, number) => {
                let mut asked = json!({ "sha": head.as_str() });
                if let Some(method) = merging.method {
                    asked["merge_method"] = json!(method);
                }
                if let Some(title) = merging.title {
                    asked["commit_title"] = json!(format!("{title} (#{number})"));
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

impl MergedSource for Github {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        self.landed(&self.here()?, limit)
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
