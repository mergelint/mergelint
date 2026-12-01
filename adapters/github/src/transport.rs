use mergelint_ports::SourceError;
use serde_json::Value;
use std::fmt;
use std::io::{ErrorKind, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

pub trait Transport: fmt::Debug {
    fn graphql(&self, body: &Value) -> Result<Value, SourceError>;
    fn get(&self, path: &str) -> Result<Value, SourceError>;
    fn post(&self, path: &str, body: &Value) -> Result<Value, SourceError>;
    fn patch(&self, path: &str, body: &Value) -> Result<Value, SourceError>;
    fn put(&self, path: &str, body: &Value) -> Result<Value, SourceError>;

    fn download(&self, path: &str) -> Result<Vec<u8>, SourceError>;

    fn is_cli(&self) -> bool {
        false
    }
}

const PUBLIC: &str = "https://api.github.com";
const DOWNLOADED_AT_MOST: u64 = 200 * 1024 * 1024;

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

#[derive(Clone)]
pub struct Http {
    endpoints: Endpoints,
    token: Option<String>,
    agent: ureq::Agent,
}

impl fmt::Debug for Http {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Http")
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl Http {
    pub fn new(endpoints: Endpoints, token: &str) -> Self {
        Self::reaching(endpoints, Some(token.to_owned()))
    }

    pub fn anonymous(endpoints: Endpoints) -> Self {
        Self::reaching(endpoints, None)
    }

    fn reaching(endpoints: Endpoints, token: Option<String>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build()
            .new_agent();
        Self {
            endpoints,
            token,
            agent,
        }
    }

    fn authorized<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        match &self.token {
            Some(token) => request.header("Authorization", format!("Bearer {token}")),
            None => request,
        }
    }

    fn read(mut response: ureq::http::Response<ureq::Body>) -> Result<Value, SourceError> {
        let status = response.status();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|error| SourceError(format!("GitHub's answer could not be read: {error}")))?;
        let parsed: Option<Value> = serde_json::from_str(&text).ok();
        if status.is_success() {
            return parsed
                .ok_or_else(|| SourceError("GitHub's answer is empty or not JSON".to_owned()));
        }
        let reason = parsed
            .as_ref()
            .and_then(|reply| reply["message"].as_str())
            .unwrap_or("no reason given");
        let hint = match status.as_u16() {
            401 | 403 => "; the token is read from GITHUB_TOKEN or GH_TOKEN",
            404 => "; a repository the token cannot see answers this way too",
            _ => "",
        };
        Err(SourceError(format!(
            "GitHub did not accept the request: {reason} (HTTP {}){hint}",
            status.as_u16()
        )))
    }

    fn unreached(error: &ureq::Error) -> SourceError {
        SourceError(format!("GitHub could not be reached: {error}"))
    }

    fn send(&self, url: &str, body: &Value) -> Result<Value, SourceError> {
        self.authorized(self.agent.post(url))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "mergelint")
            .send_json(body)
            .map_err(|error| Self::unreached(&error))
            .and_then(Self::read)
    }
}

impl Transport for Http {
    fn graphql(&self, body: &Value) -> Result<Value, SourceError> {
        self.send(&self.endpoints.graphql, body)
    }

    fn get(&self, path: &str) -> Result<Value, SourceError> {
        self.authorized(self.agent.get(format!("{}/{path}", self.endpoints.rest)))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "mergelint")
            .call()
            .map_err(|error| Self::unreached(&error))
            .and_then(Self::read)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, SourceError> {
        self.send(&format!("{}/{path}", self.endpoints.rest), body)
    }

    fn download(&self, path: &str) -> Result<Vec<u8>, SourceError> {
        let mut response = self
            .authorized(self.agent.get(format!("{}/{path}", self.endpoints.rest)))
            .header("Accept", "application/octet-stream")
            .header("User-Agent", "mergelint")
            .call()
            .map_err(|error| Self::unreached(&error))?;
        if !response.status().is_success() {
            return Self::read(response).map(|_| Vec::new());
        }
        response
            .body_mut()
            .with_config()
            .limit(DOWNLOADED_AT_MOST)
            .read_to_vec()
            .map_err(|error| SourceError(format!("GitHub's answer could not be read: {error}")))
    }

    fn patch(&self, path: &str, body: &Value) -> Result<Value, SourceError> {
        self.authorized(self.agent.patch(format!("{}/{path}", self.endpoints.rest)))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "mergelint")
            .send_json(body)
            .map_err(|error| Self::unreached(&error))
            .and_then(Self::read)
    }

    fn put(&self, path: &str, body: &Value) -> Result<Value, SourceError> {
        self.authorized(self.agent.put(format!("{}/{path}", self.endpoints.rest)))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "mergelint")
            .send_json(body)
            .map_err(|error| Self::unreached(&error))
            .and_then(Self::read)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cli {
    program: String,
    hostname: Option<String>,
}

impl Cli {
    pub fn new(program: &str, hostname: Option<&str>) -> Self {
        Self {
            program: program.to_owned(),
            hostname: hostname.map(str::to_owned),
        }
    }

    fn run(
        &self,
        arguments: &[&str],
        input: Option<&Value>,
        query: bool,
    ) -> Result<Value, SourceError> {
        let mut command = Command::new(&self.program);
        command.arg("api").args(arguments);
        if let Some(hostname) = &self.hostname {
            command.args(["--hostname", hostname]);
        }
        let mut child = command
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                SourceError(format!(
                    "the GitHub CLI ({}) did not start: {error}; without it, mergelint needs GITHUB_TOKEN or GH_TOKEN, and a repository it can name, from GITHUB_REPOSITORY or an origin remote on github.com",
                    self.program
                ))
            })?;
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            match stdin.write_all(input.to_string().as_bytes()) {
                Err(error) if error.kind() != ErrorKind::BrokenPipe => {
                    return Err(SourceError(format!(
                        "the GitHub CLI did not take the request: {error}"
                    )));
                }
                _ => {}
            }
        }
        let output = child
            .wait_with_output()
            .map_err(|error| SourceError(format!("the GitHub CLI did not finish: {error}")))?;
        let printed: Option<Value> = serde_json::from_slice(&output.stdout).ok();
        match printed {
            Some(reply) if output.status.success() || query && !reply["errors"].is_null() => {
                Ok(reply)
            }
            None if output.status.success() => Err(SourceError(
                "the GitHub CLI printed nothing, or something that is not JSON".to_owned(),
            )),
            _ => Err(SourceError(format!(
                "GitHub did not accept the request: {}",
                String::from_utf8_lossy(&output.stderr)
                    .trim()
                    .trim_start_matches("gh: ")
            ))),
        }
    }
}

impl Transport for Cli {
    fn is_cli(&self) -> bool {
        true
    }

    fn graphql(&self, body: &Value) -> Result<Value, SourceError> {
        self.run(&["graphql", "--input", "-"], Some(body), true)
    }

    fn get(&self, path: &str) -> Result<Value, SourceError> {
        self.run(&[path], None, false)
    }

    fn download(&self, path: &str) -> Result<Vec<u8>, SourceError> {
        let mut command = Command::new(&self.program);
        command
            .args(["api", "--header", "Accept: application/octet-stream", path])
            .stdin(Stdio::null());
        if let Some(hostname) = &self.hostname {
            command.args(["--hostname", hostname]);
        }
        let output = command.output().map_err(|error| {
            SourceError(format!(
                "the GitHub CLI ({}) did not start: {error}",
                self.program
            ))
        })?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(SourceError(format!(
                "GitHub did not accept the request: {}",
                String::from_utf8_lossy(&output.stderr)
                    .trim()
                    .trim_start_matches("gh: ")
            )))
        }
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, SourceError> {
        self.run(
            &[path, "--method", "POST", "--input", "-"],
            Some(body),
            false,
        )
    }

    fn patch(&self, path: &str, body: &Value) -> Result<Value, SourceError> {
        self.run(
            &[path, "--method", "PATCH", "--input", "-"],
            Some(body),
            false,
        )
    }

    fn put(&self, path: &str, body: &Value) -> Result<Value, SourceError> {
        self.run(
            &[path, "--method", "PUT", "--input", "-"],
            Some(body),
            false,
        )
    }
}
