use mergelint_adapter_command::CommandForge;
use mergelint_adapter_github::{Endpoints, Github, GithubApi, repository_of};
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_ports::{ChangeSource, MergedSource, RecordWriter};
use std::path::Path;

#[derive(Debug)]
pub enum Forge {
    Command(CommandForge),
    Api(GithubApi),
    Cli(Github),
}

fn set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn api(config: &Config) -> Option<GithubApi> {
    let token = set("GITHUB_TOKEN").or_else(|| set("GH_TOKEN"))?;
    let rest = set("GITHUB_API_URL");
    let repository = match set("GITHUB_REPOSITORY") {
        Some(repository) => repository,
        None => {
            let origin = Local::new(Path::new(".")).origin()?;
            let (host, repository) = repository_of(&origin)?;
            (host == "github.com" || rest.is_some()).then_some(repository)?
        }
    };
    let endpoints = Endpoints::from(rest.as_deref(), set("GITHUB_GRAPHQL_URL").as_deref());
    GithubApi::new(
        endpoints,
        &token,
        &repository,
        &config.prefix,
        &config.writers,
    )
    .ok()
}

impl Forge {
    pub fn of(config: &Config) -> Self {
        if let Some(command) = &config.forge {
            return Self::Command(CommandForge::new(command, &config.prefix, &config.writers));
        }
        match api(config) {
            Some(api) => Self::Api(api),
            None => Self::Cli(Github::new("gh", &config.prefix, &config.writers)),
        }
    }

    pub fn changes(&self) -> &dyn ChangeSource {
        match self {
            Self::Command(command) => command,
            Self::Api(api) => api,
            Self::Cli(cli) => cli,
        }
    }

    pub fn history(&self) -> &dyn MergedSource {
        match self {
            Self::Command(command) => command,
            Self::Api(api) => api,
            Self::Cli(cli) => cli,
        }
    }

    pub fn records(&self) -> &dyn RecordWriter {
        match self {
            Self::Command(command) => command,
            Self::Api(api) => api,
            Self::Cli(cli) => cli,
        }
    }
}
