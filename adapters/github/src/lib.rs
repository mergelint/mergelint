mod landed;
mod lander;
mod pull;
mod read;
mod records;
mod releases;
mod transport;

use read::{between, commit_sheet, encoded, in_order, linked, partial, shaped, shapeless};

pub use transport::Endpoints;

use landed::{LOOKED_AT_ONCE, each};
use mergelint_model::{Change, Delta, FileLines, REPLACED_AT_MOST, Sha};
use mergelint_ports::{
    ChangeSource, Lander, Merged, MergedSource, Merging, RecordWriter, RulesSource, SourceError,
};
use pull::{read, replaced};
use serde_json::{Value, json};
use transport::{Cli, Http, Transport};

const HEAD: &str = "fragment head on Commit { comments(first: 100) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } statusCheckRollup { contexts(first: 100) { nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } } pageInfo { hasNextPage endCursor } } } }";
const MORE_OF_HEAD: &str = "query($owner: String!, $name: String!, $sha: GitObjectID!, $comments: String, $checks: String, $withComments: Boolean!, $withChecks: Boolean!) { repository(owner: $owner, name: $name) { object(oid: $sha) { ... on Commit { comments(first: 100, after: $comments) @include(if: $withComments) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } statusCheckRollup @include(if: $withChecks) { contexts(first: 100, after: $checks) { nodes { __typename ... on CheckRun { name status conclusion } ... on StatusContext { context state } } pageInfo { hasNextPage endCursor } } } } } } }";
const PULL: &str = "fragment pull on PullRequest { number headRefOid title body changedFiles isDraft state baseRefName baseRef { target { oid } } baseRepository { defaultBranchRef { name } } labels(first: 100) { totalCount nodes { name } } latestOpinionatedReviews(first: 100, writersOnly: true) { nodes { state author { login } commit { oid } } } author { login __typename } authorAssociation comments(first: 100, after: $comments) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } files(first: 100, after: $files) { nodes { path changeType } pageInfo { hasNextPage endCursor } } commits(last: 1) { totalCount nodes { commit { ...head } } } }";
const ONE: &str = "query($owner: String!, $name: String!, $number: Int!, $comments: String, $files: String) { repository(owner: $owner, name: $name) { pullRequest(number: $number) { ...pull } } }";
const MINIMIZE: &str = "mutation($id: ID!) { minimizeComment(input: {subjectId: $id, classifier: OUTDATED}) { minimizedComment { isMinimized } } }";
const BRANCH: &str = "query($owner: String!, $name: String!, $branch: String!, $after: String) { repository(owner: $owner, name: $name) { pullRequests(headRefName: $branch, first: 100, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) { nodes { number isCrossRepository headRefName } pageInfo { hasNextPage endCursor } } } }";
const BEFORE: &str = "fragment before on Commit { oid comments(first: 100) { nodes { id isMinimized viewerCanMinimize author { login } authorAssociation body createdAt } pageInfo { hasNextPage endCursor } } }";
const OWN: &str = "fragment own on Commit { oid messageHeadline messageBody changedFilesIfAvailable author { name user { login __typename } } parents(first: 1) { nodes { oid } } ...head }";
const RULES: &str = "query($owner: String!, $name: String!, $expression: String!) { repository(owner: $owner, name: $name) { object(expression: $expression) { ... on Blob { text isTruncated isBinary } } } }";
const COMMIT: &str = "query($owner: String!, $name: String!, $sha: GitObjectID!) { repository(owner: $owner, name: $name) { defaultBranchRef { name target { oid } } object(oid: $sha) { ... on Commit { associatedPullRequests(first: 10) { nodes { number headRefOid baseRefName isCrossRepository repository { nameWithOwner } } } ...own } } } }";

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

const PERMISSION: &str = "query($owner: String!, $name: String!) { viewer { login } repository(owner: $owner, name: $name) { viewerPermission } }";

#[derive(Debug)]
pub struct Access {
    pub login: Option<String>,
    pub permission: String,
}

impl Github {
    pub fn access(&self) -> Result<Access, SourceError> {
        let at = self.here()?;
        let data = self.query(PERMISSION, json!({ "owner": at.owner, "name": at.name }))?;
        let permission = data["repository"]["viewerPermission"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| {
                SourceError(format!(
                    "GitHub does not show the repository {}/{}",
                    at.owner, at.name
                ))
            })?;
        Ok(Access {
            login: data["viewer"]["login"].as_str().map(str::to_owned),
            permission,
        })
    }

    pub fn repository(&self) -> Option<String> {
        self.repository
            .as_ref()
            .map(|at| format!("{}/{}", at.owner, at.name))
    }

    pub fn through_the_cli(&self) -> bool {
        self.transport.is_cli()
    }
}

impl RulesSource for Github {
    fn rules(&self) -> Result<Option<String>, SourceError> {
        self.rules_in("HEAD", "the default branch")
    }

    fn rules_at(&self, commit: &Sha) -> Result<Option<String>, SourceError> {
        self.rules_in(commit.as_str(), &format!("the commit {commit}"))
    }
}

impl Github {
    fn rules_in(&self, revision: &str, named: &str) -> Result<Option<String>, SourceError> {
        let at = self.here().map_err(|_| {
            SourceError(format!(
                "mergelint cannot tell which repository this is, so it cannot read the rules on {named}; set GITHUB_REPOSITORY to owner/name or add an origin remote"
            ))
        })?;
        let data = self.query(
            RULES,
            json!({ "owner": at.owner, "name": at.name, "expression": format!("{revision}:mergelint.toml") }),
        )?;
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
                "GitHub did not give the whole of mergelint.toml on {named} of {}/{} as text; the rules cannot be read from part of it",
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

    fn behind(&self, reference: &str, change: &Change) -> Result<u64, SourceError> {
        let (Place::Pull(at, _) | Place::Commit(at, _)) = self.place(reference)?;
        let base = change.proposed.default_branch.as_deref().unwrap_or("HEAD");
        self.compared(&at, base, &change.head, 1)?["behind_by"]
            .as_u64()
            .ok_or_else(|| shapeless(base, &change.head))
    }

    fn lines(&self, reference: &str, change: &Change) -> Result<Vec<FileLines>, SourceError> {
        match self.place(reference)? {
            Place::Pull(at, number) => self.lines_of_pull(&at, number),
            Place::Commit(at, sha) => match self.heading_pull(&at, &sha)? {
                Some(number) => self.lines_of_pull(&at, number),
                None => {
                    let base = self.base(reference, change).ok_or_else(|| {
                        SourceError(format!(
                            "what the commit {sha} is based on is not known, so the lines it adds are not either"
                        ))
                    })?;
                    self.lines_since(&at, &base, &sha)
                }
            },
        }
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

impl MergedSource for Github {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError> {
        self.landed(&self.here()?, limit)
    }
}
