use crate::pull::read;
use mergelint_model::Change;
use mergelint_ports::{ChangeSource, Merged, MergedSource, RecordWriter, SourceError};
use serde_json::{Value, json};
use std::fmt;
use std::time::Duration;

const PULL: &str = "fragment pull on PullRequest { number headRefOid title body changedFiles author { login __typename } comments(first: 100, after: $comments) { nodes { author { login } authorAssociation body } pageInfo { hasNextPage endCursor } } files(first: 100, after: $files) { nodes { path } pageInfo { hasNextPage endCursor } } commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } } pageInfo { hasNextPage } } } } } } }";
const ONE: &str = "query($owner: String!, $name: String!, $number: Int!, $comments: String, $files: String) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { ...pull } } }";
const LIST: &str = "query($owner: String!, $name: String!, $limit: Int!, $after: String, $comments: String, $files: String) { repository(owner: $owner, name: $name) { pullRequests(states: [MERGED], first: $limit, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) { nodes { ...pull } pageInfo { hasNextPage endCursor } } } }";
const BRANCH: &str = "query($owner: String!, $name: String!, $branch: String!) { repository(owner: $owner, name: $name) { pullRequests(headRefName: $branch, states: [OPEN], first: 1) { nodes { number } } } }";

const PUBLIC: &str = "https://api.github.com";
const PAGES: usize = 200;
const LISTED_AT_ONCE: usize = 25;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub rest: String,
    pub graphql: String,
}

impl Endpoints {
    pub fn from(rest: Option<&str>, graphql: Option<&str>) -> Self {
        let rest = rest.unwrap_or(PUBLIC).trim_end_matches('/').to_owned();
        let graphql = match (graphql, rest.strip_suffix("/api/v3")) {
            (Some(graphql), _) => graphql.to_owned(),
            (None, Some(host)) => format!("{host}/api/graphql"),
            (None, None) => format!("{rest}/graphql"),
        };
        Self { rest, graphql }
    }
}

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
struct Place {
    owner: String,
    name: String,
    number: u64,
}

#[derive(Clone)]
pub struct GithubApi {
    endpoints: Endpoints,
    token: String,
    owner: String,
    name: String,
    prefix: String,
    writers: Vec<String>,
    agent: ureq::Agent,
}

impl fmt::Debug for GithubApi {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GithubApi")
            .field("endpoints", &self.endpoints)
            .field("owner", &self.owner)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl GithubApi {
    pub fn new(
        endpoints: Endpoints,
        token: &str,
        repository: &str,
        prefix: &str,
        writers: &[String],
    ) -> Result<Self, SourceError> {
        let (owner, name) = repository
            .split_once('/')
            .filter(|(owner, name)| !owner.is_empty() && !name.is_empty() && !name.contains('/'))
            .ok_or_else(|| SourceError(format!("{repository} is not owner/name")))?;
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent();
        Ok(Self {
            endpoints,
            token: token.to_owned(),
            owner: owner.to_owned(),
            name: name.to_owned(),
            prefix: prefix.to_owned(),
            writers: writers.to_vec(),
            agent,
        })
    }

    fn post(&self, url: &str, body: Value) -> Result<Value, SourceError> {
        let mut response = self
            .agent
            .post(url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "mergelint")
            .send_json(body)
            .map_err(|error| {
                SourceError(format!(
                    "GitHub did not accept the request: {error}; the token is read from GITHUB_TOKEN or GH_TOKEN"
                ))
            })?;
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|error| SourceError(format!("GitHub's answer could not be read: {error}")))?;
        serde_json::from_str(&text)
            .map_err(|error| SourceError(format!("GitHub's answer is not JSON: {error}")))
    }

    fn query(&self, query: &str, variables: Value) -> Result<Value, SourceError> {
        let reply = self.post(
            &self.endpoints.graphql,
            json!({ "query": query, "variables": variables }),
        )?;
        match reply["errors"][0]["message"].as_str() {
            Some(message) => Err(SourceError(format!("GitHub refused the query: {message}"))),
            None => Ok(reply["data"].clone()),
        }
    }

    fn here(&self, number: u64) -> Place {
        Place {
            owner: self.owner.clone(),
            name: self.name.clone(),
            number,
        }
    }

    fn place(&self, reference: &str) -> Result<Place, SourceError> {
        let plain = reference.strip_prefix('#').unwrap_or(reference);
        if let Ok(number) = plain.parse() {
            return Ok(self.here(number));
        }
        if let Some(place) = linked(reference) {
            return Ok(place);
        }
        let data = self.query(
            BRANCH,
            json!({ "owner": self.owner, "name": self.name, "branch": reference }),
        )?;
        data["repository"]["pullRequests"]["nodes"][0]["number"]
            .as_u64()
            .map(|number| self.here(number))
            .ok_or_else(|| {
                SourceError(format!(
                    "no open pull request in {}/{} has the branch {reference} as its head",
                    self.owner, self.name
                ))
            })
    }

    fn pull(&self, place: &Place) -> Result<Value, SourceError> {
        let mut comments = Value::Null;
        let mut files = Value::Null;
        let mut whole: Option<Value> = None;
        for _ in 0..PAGES {
            let data = self.query(
                &format!("{ONE} {PULL}"),
                json!({
                    "owner": place.owner,
                    "name": place.name,
                    "number": place.number,
                    "comments": comments,
                    "files": files
                }),
            )?;
            let node = &data["repository"]["pullRequest"];
            if node.is_null() {
                return Err(SourceError(format!(
                    "there is no pull request {} in {}/{}",
                    place.number, place.owner, place.name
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
                return Ok(gathered);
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
            "the pull request {} has more comments or files than can be read",
            place.number
        )))
    }
}

fn linked(reference: &str) -> Option<Place> {
    let mut parts = reference.split_once("://")?.1.split('/');
    let (_, owner, name, kind, number) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    (kind == "pull").then_some(())?;
    Some(Place {
        owner: owner.to_owned(),
        name: name.to_owned(),
        number: number.parse().ok()?,
    })
}

fn partial(node: &Value) -> bool {
    ["comments", "files"]
        .iter()
        .any(|connection| node[*connection]["pageInfo"]["hasNextPage"].as_bool() == Some(true))
}

fn shaped(node: &Value) -> Result<Value, SourceError> {
    let checks = &node["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"];
    if checks["pageInfo"]["hasNextPage"].as_bool() == Some(true) {
        return Err(SourceError(
            "the head has more than 100 CI checks; it cannot be judged from part of them"
                .to_owned(),
        ));
    }
    let login = |author: &Value| author["login"].as_str().unwrap_or("ghost").to_owned();
    let nodes = |connection: &Value| connection["nodes"].as_array().cloned().unwrap_or_default();
    let comments: Vec<Value> = nodes(&node["comments"])
        .iter()
        .map(|comment| {
            json!({
                "author": { "login": login(&comment["author"]) },
                "authorAssociation": comment["authorAssociation"],
                "body": comment["body"]
            })
        })
        .collect();
    Ok(json!({
        "headRefOid": node["headRefOid"],
        "title": node["title"],
        "body": node["body"],
        "changedFiles": node["changedFiles"],
        "author": {
            "login": login(&node["author"]),
            "is_bot": node["author"]["__typename"].as_str() == Some("Bot")
        },
        "comments": comments,
        "files": nodes(&node["files"]),
        "statusCheckRollup": nodes(checks)
    }))
}

impl ChangeSource for GithubApi {
    fn change(&self, reference: &str) -> Result<Change, SourceError> {
        let pull = self.pull(&self.place(reference)?)?;
        read(&pull, reference, &self.prefix, &self.writers)
    }
}

impl MergedSource for GithubApi {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        let mut found = Vec::new();
        let mut after = Value::Null;
        while found.len() < limit {
            let data = self.query(
                &format!("{LIST} {PULL}"),
                json!({
                    "owner": self.owner,
                    "name": self.name,
                    "limit": (limit - found.len()).min(LISTED_AT_ONCE),
                    "after": after,
                    "comments": null,
                    "files": null
                }),
            )?;
            let pulls = &data["repository"]["pullRequests"];
            let nodes = pulls["nodes"]
                .as_array()
                .ok_or_else(|| SourceError("GitHub gave no pull requests".to_owned()))?;
            for node in nodes {
                let number = node["number"].as_u64().unwrap_or_default();
                let reference = format!("#{number}");
                let pull = if partial(node) {
                    self.pull(&self.here(number))
                } else {
                    shaped(node)
                };
                found.push(Merged {
                    title: node["title"].as_str().unwrap_or_default().to_owned(),
                    change: pull
                        .and_then(|pull| read(&pull, &reference, &self.prefix, &self.writers)),
                    reference,
                });
            }
            if nodes.is_empty() || pulls["pageInfo"]["hasNextPage"].as_bool() != Some(true) {
                break;
            }
            after = pulls["pageInfo"]["endCursor"].clone();
        }
        Ok(found)
    }
}

impl RecordWriter for GithubApi {
    fn write(&self, reference: &str, comment: &str) -> Result<(), SourceError> {
        let place = self.place(reference)?;
        let url = format!(
            "{}/repos/{}/{}/issues/{}/comments",
            self.endpoints.rest, place.owner, place.name, place.number
        );
        self.post(&url, json!({ "body": comment })).map(|_| ())
    }
}
