use serde_json::{Value, json};

pub const ONTO: &str = "5eed5eed5eed5eed5eed5eed5eed5eed5eed5eed";

#[derive(Debug, Clone, PartialEq)]
pub struct Pull {
    pub number: u64,
    pub head: String,
    pub title: String,
    pub body: String,
    pub opened_by: String,
    pub opened_by_a_bot: bool,
    pub comments: Vec<Value>,
    pub more_comments: Option<String>,
    pub commit_comments: Vec<Value>,
    pub files: Vec<String>,
    pub renamed: Vec<String>,
    pub changed_files: Option<u64>,
    pub checks: Vec<Value>,
    pub more_checks: Option<String>,
    pub commits: u64,
    pub merged_at: Option<String>,
    pub draft: bool,
    pub state: String,
    pub labels: Vec<String>,
    pub into: String,
    pub onto: Option<String>,
    pub reviews: Vec<Value>,
    pub association: String,
}

pub fn review(by: &str, state: &str, at: &str) -> Value {
    json!({ "state": state, "author": { "login": by }, "commit": { "oid": at } })
}

impl Pull {
    pub fn at(head: &str) -> Self {
        Self {
            number: 7,
            head: head.to_owned(),
            title: "fix(list): stop the flicker".to_owned(),
            body: "## Why\nIt flickered.\n".to_owned(),
            opened_by: "octo".to_owned(),
            opened_by_a_bot: false,
            comments: Vec::new(),
            more_comments: None,
            commit_comments: Vec::new(),
            files: Vec::new(),
            renamed: Vec::new(),
            changed_files: None,
            checks: Vec::new(),
            more_checks: None,
            commits: 1,
            merged_at: None,
            draft: false,
            state: "OPEN".to_owned(),
            labels: Vec::new(),
            into: "main".to_owned(),
            onto: Some(ONTO.to_owned()),
            reviews: Vec::new(),
            association: "MEMBER".to_owned(),
        }
    }

    pub fn node(&self) -> Value {
        let listed = |paths: &[String], how: &str| -> Vec<Value> {
            paths
                .iter()
                .map(|path| json!({ "path": path, "changeType": how }))
                .collect()
        };
        let mut files = listed(&self.files, "MODIFIED");
        files.extend(listed(&self.renamed, "RENAMED"));
        json!({
            "id": format!("PR_{}", self.number),
            "number": self.number,
            "headRefOid": self.head,
            "title": self.title,
            "body": self.body,
            "isDraft": self.draft,
            "state": self.state,
            "baseRefName": self.into,
            "baseRef": self.onto.as_ref().map(|onto| json!({ "target": { "oid": onto } })),
            "baseRepository": { "defaultBranchRef": { "name": "main" } },
            "labels": {
                "totalCount": self.labels.len(),
                "nodes": self.labels.iter().map(|name| json!({ "name": name })).collect::<Vec<Value>>()
            },
            "latestOpinionatedReviews": { "nodes": self.reviews },
            "changedFiles": self.changed_files.unwrap_or(files.len() as u64),
            "author": {
                "login": self.opened_by,
                "__typename": if self.opened_by_a_bot { "Bot" } else { "User" }
            },
            "authorAssociation": self.association,
            "comments": {
                "nodes": self.comments,
                "pageInfo": {
                    "hasNextPage": self.more_comments.is_some(),
                    "endCursor": self.more_comments
                }
            },
            "files": {
                "nodes": files,
                "pageInfo": { "hasNextPage": false, "endCursor": "f1" }
            },
            "commits": {
                "totalCount": self.commits,
                "nodes": [{
                    "commit": head(&self.commit_comments, None, &self.checks, self.more_checks.as_deref())
                }]
            }
        })
    }

    pub fn reply(&self) -> String {
        one(self.node())
    }

    pub fn merged_into(&self, repository: &str) -> Value {
        let mut node = self.node();
        if let Some(fields) = node.as_object_mut() {
            fields.insert("merged".to_owned(), json!(true));
            fields.insert("state".to_owned(), json!("MERGED"));
            fields.insert("mergedAt".to_owned(), json!(self.merged_at));
            fields.insert("baseRefName".to_owned(), json!("main"));
            fields.insert(
                "repository".to_owned(),
                json!({ "nameWithOwner": repository }),
            );
        }
        node
    }
}

fn page(nodes: &[Value], more: Option<&str>) -> Value {
    json!({
        "nodes": nodes,
        "pageInfo": { "hasNextPage": more.is_some(), "endCursor": more }
    })
}

fn head(
    comments: &[Value],
    more_comments: Option<&str>,
    checks: &[Value],
    more_checks: Option<&str>,
) -> Value {
    json!({
        "comments": page(comments, more_comments),
        "statusCheckRollup": { "contexts": page(checks, more_checks) }
    })
}

pub fn rest_of_head(
    comments: Option<(&[Value], Option<&str>)>,
    checks: Option<(&[Value], Option<&str>)>,
) -> String {
    let mut commit = serde_json::Map::new();
    if let Some((nodes, more)) = comments {
        commit.insert("comments".to_owned(), page(nodes, more));
    }
    if let Some((nodes, more)) = checks {
        commit.insert(
            "statusCheckRollup".to_owned(),
            json!({ "contexts": page(nodes, more) }),
        );
    }
    json!({ "data": { "repository": { "object": commit } } }).to_string()
}

pub fn comment(login: &str, association: &str, body: &str, at: &str) -> Value {
    json!({
        "id": format!("comment-{at}"),
        "isMinimized": false,
        "viewerCanMinimize": true,
        "author": { "login": login },
        "authorAssociation": association,
        "body": body,
        "createdAt": format!("2026-11-27T10:{at}:00Z")
    })
}

pub fn check_run(name: &str, status: &str, conclusion: &str) -> Value {
    json!({ "__typename": "CheckRun", "name": name, "status": status, "conclusion": conclusion })
}

pub fn one(node: Value) -> String {
    json!({ "data": { "repository": { "pullRequest": node } } }).to_string()
}

pub fn line(commits: &[(&str, Option<&str>)]) -> String {
    let nodes: Vec<Value> = commits
        .iter()
        .map(|(sha, parent)| {
            let parents: Vec<Value> = parent.iter().map(|oid| json!({ "oid": oid })).collect();
            json!({ "oid": sha, "parents": { "nodes": parents } })
        })
        .collect();
    json!({ "data": { "repository": { "object": { "history": { "nodes": nodes } } } } }).to_string()
}

pub fn no_line() -> String {
    json!({ "data": { "repository": { "object": null } } }).to_string()
}

fn aliased(repository: Option<&str>, commits: Vec<Value>) -> String {
    let mut fields = serde_json::Map::new();
    if let Some(repository) = repository {
        fields.insert("nameWithOwner".to_owned(), json!(repository));
        fields.insert("defaultBranchRef".to_owned(), json!({ "name": "main" }));
    }
    for (index, commit) in commits.into_iter().enumerate() {
        fields.insert(format!("c{index}"), commit);
    }
    json!({ "data": { "repository": fields } }).to_string()
}

pub fn landed(repository: &str, commits: &[(&str, Option<Value>)]) -> String {
    aliased(
        Some(repository),
        commits
            .iter()
            .map(|(sha, pull)| {
                let pulls: Vec<&Value> = pull.iter().collect();
                json!({ "oid": sha, "associatedPullRequests": { "nodes": pulls } })
            })
            .collect(),
    )
}

pub fn own(commits: &[&Commit]) -> String {
    aliased(None, commits.iter().map(|commit| commit.object()).collect())
}

pub fn branch(name: &str, number: Option<u64>) -> String {
    let own: Vec<(u64, bool)> = number.into_iter().map(|number| (number, false)).collect();
    branches(name, &own, None)
}

pub fn branches(name: &str, pulls: &[(u64, bool)], more: Option<&str>) -> String {
    let nodes: Vec<Value> = pulls
        .iter()
        .map(|(number, from_a_fork)| {
            json!({ "number": number, "isCrossRepository": from_a_fork, "headRefName": name })
        })
        .collect();
    json!({ "data": { "repository": { "pullRequests": {
        "nodes": nodes,
        "pageInfo": { "hasNextPage": more.is_some(), "endCursor": more }
    } } } })
    .to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    pub sha: String,
    pub headline: String,
    pub body: String,
    pub login: Option<String>,
    pub name: String,
    pub comments: Vec<Value>,
    pub more_comments: Option<String>,
    pub checks: Vec<Value>,
    pub more_checks: Option<String>,
    pub changed_files: Option<u64>,
    pub pulls: Vec<(u64, String, String, String)>,
    pub default_branch: Option<String>,
    pub onto: Option<String>,
    pub parent: Option<String>,
}

impl Commit {
    pub fn at(sha: &str) -> Self {
        Self {
            sha: sha.to_owned(),
            headline: "fix: stop the flicker".to_owned(),
            body: "One render instead of two.".to_owned(),
            login: Some("octo".to_owned()),
            name: "Octo Cat".to_owned(),
            comments: Vec::new(),
            more_comments: None,
            checks: Vec::new(),
            more_checks: None,
            changed_files: Some(1),
            pulls: Vec::new(),
            default_branch: Some("main".to_owned()),
            onto: Some(ONTO.to_owned()),
            parent: Some("9".repeat(40)),
        }
    }

    pub fn object(&self) -> Value {
        let mut object = head(
            &self.comments,
            self.more_comments.as_deref(),
            &self.checks,
            self.more_checks.as_deref(),
        );
        let pulls: Vec<Value> = self
            .pulls
            .iter()
            .map(|(number, head, repository, base)| {
                json!({
                    "number": number,
                    "headRefOid": head,
                    "baseRefName": base,
                    "isCrossRepository": repository != "acme/widgets",
                    "repository": { "nameWithOwner": repository }
                })
            })
            .collect();
        let user = self
            .login
            .as_ref()
            .map(|login| json!({ "login": login, "__typename": "User" }));
        if let Some(fields) = object.as_object_mut() {
            fields.insert("oid".to_owned(), json!(self.sha));
            fields.insert("messageHeadline".to_owned(), json!(self.headline));
            fields.insert("messageBody".to_owned(), json!(self.body));
            fields.insert(
                "changedFilesIfAvailable".to_owned(),
                json!(self.changed_files),
            );
            fields.insert(
                "author".to_owned(),
                json!({ "name": self.name, "user": user }),
            );
            fields.insert(
                "associatedPullRequests".to_owned(),
                json!({ "nodes": pulls }),
            );
            let parents: Vec<Value> = self
                .parent
                .iter()
                .map(|parent| json!({ "oid": parent }))
                .collect();
            fields.insert("parents".to_owned(), json!({ "nodes": parents }));
        }
        object
    }

    pub fn reply(&self) -> String {
        let object = self.object();
        let default = self
            .default_branch
            .as_ref()
            .map(|name| json!({ "name": name, "target": self.onto.as_ref().map(|onto| json!({ "oid": onto })) }));
        json!({ "data": { "repository": { "defaultBranchRef": default, "object": object } } })
            .to_string()
    }
}

pub fn compared(ahead: u64, base: &str, paths: &[&str]) -> String {
    let files: Vec<Value> = paths
        .iter()
        .map(|path| json!({ "filename": path }))
        .collect();
    json!({
        "status": if ahead == 0 { "behind" } else { "ahead" },
        "ahead_by": ahead,
        "total_commits": ahead,
        "merge_base_commit": { "sha": base },
        "files": files
    })
    .to_string()
}

pub fn compared_through(base: &str, commits: &[&str], paths: &[&str]) -> String {
    let mut compared: Value =
        serde_json::from_str(&compared(commits.len() as u64, base, paths)).unwrap_or_default();
    compared["commits"] = commits.iter().map(|sha| json!({ "sha": sha })).collect();
    compared.to_string()
}

pub fn no_commit() -> String {
    json!({ "data": { "repository": { "object": null } } }).to_string()
}

fn moved(files: &[(&str, Option<&str>)]) -> Vec<Value> {
    files
        .iter()
        .map(|(now, before)| match before {
            Some(before) => {
                json!({ "filename": now, "previous_filename": before, "status": "renamed" })
            }
            None => json!({ "filename": now, "status": "modified" }),
        })
        .collect()
}

pub fn commit_files_moved(files: &[(&str, Option<&str>)]) -> String {
    json!({ "files": moved(files) }).to_string()
}

pub fn compared_moved(ahead: u64, base: &str, files: &[(&str, Option<&str>)]) -> String {
    json!({
        "status": "ahead",
        "ahead_by": ahead,
        "total_commits": ahead,
        "merge_base_commit": { "sha": base },
        "files": moved(files)
    })
    .to_string()
}

pub fn pull_files(files: &[(&str, Option<&str>)]) -> String {
    Value::Array(moved(files)).to_string()
}

pub fn commit_files(paths: &[&str]) -> String {
    let files: Vec<Value> = paths
        .iter()
        .map(|path| json!({ "filename": path }))
        .collect();
    json!({ "files": files }).to_string()
}
