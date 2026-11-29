use mergelint_adapter_command::CommandForge;
use mergelint_adapter_github::{Endpoints, Github, repository_of};
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_ports::{ChangeSource, Checkout, Lander, MergedSource, RecordWriter, RulesSource};
use std::path::Path;

#[derive(Debug)]
pub enum Forge {
    Command(CommandForge),
    Github(Github),
}

fn set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

pub fn resolved(reference: &str) -> Result<String, String> {
    if reference == "HEAD" {
        Local::new(Path::new("."))
            .head()
            .map(|sha| sha.to_string())
            .map_err(|error| error.to_string())
    } else {
        Ok(reference.to_owned())
    }
}

fn github(config: &Config) -> Result<Github, String> {
    let rest = set("GITHUB_API_URL");
    let located = match set("GITHUB_REPOSITORY") {
        Some(repository) => {
            let host = match set("GITHUB_SERVER_URL") {
                None => "github.com".to_owned(),
                Some(server) => {
                    repository_of(&format!("{}/owner/name", server.trim_end_matches('/')))
                        .map(|(host, _)| host)
                        .ok_or_else(|| {
                            format!(
                                "GITHUB_SERVER_URL is {server}, which is not the address of a host such as https://github.example.com"
                            )
                        })?
                }
            };
            repository_of(&format!("https://{host}/{repository}")).or(Some((host, repository)))
        }
        None => Local::new(Path::new("."))
            .origin()
            .and_then(|origin| repository_of(&origin)),
    };
    let repository = located.as_ref().map(|(_, repository)| repository.as_str());
    let elsewhere = located
        .as_ref()
        .map(|(host, _)| host.as_str())
        .filter(|host| !host.eq_ignore_ascii_case("github.com"));
    let token = set("GITHUB_TOKEN").or_else(|| set("GH_TOKEN"));
    let built = match token {
        Some(token) if elsewhere.is_none() || rest.is_some() => Github::with_token(
            Endpoints::from(rest.as_deref(), set("GITHUB_GRAPHQL_URL").as_deref()),
            &token,
            repository,
            &config.prefix,
            &config.writers,
        ),
        _ => Github::with_cli("gh", elsewhere, repository, &config.prefix, &config.writers),
    };
    let host = located
        .as_ref()
        .map_or("github.com", |(host, _)| host.as_str());
    built
        .map(|github| {
            github
                .on(host)
                .building_on_verdicts(config.builds_on_verdicts)
                .carrying(config.carries)
        })
        .map_err(|error| error.to_string())
}

impl Forge {
    pub fn of(config: &Config) -> Result<Self, String> {
        match &config.forge {
            Some(command) => Ok(Self::Command(CommandForge::new(
                command,
                &config.prefix,
                &config.writers,
            ))),
            None => github(config).map(Self::Github),
        }
    }

    pub fn changes(&self) -> &dyn ChangeSource {
        match self {
            Self::Command(command) => command,
            Self::Github(github) => github,
        }
    }

    pub fn rules(&self) -> &dyn RulesSource {
        match self {
            Self::Command(command) => command,
            Self::Github(github) => github,
        }
    }

    pub fn history(&self) -> &dyn MergedSource {
        match self {
            Self::Command(command) => command,
            Self::Github(github) => github,
        }
    }

    pub fn lander(&self) -> &dyn Lander {
        match self {
            Self::Command(command) => command,
            Self::Github(github) => github,
        }
    }

    pub fn records(&self) -> &dyn RecordWriter {
        match self {
            Self::Command(command) => command,
            Self::Github(github) => github,
        }
    }
}
