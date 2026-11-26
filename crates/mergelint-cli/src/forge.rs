use mergelint_adapter_command::CommandForge;
use mergelint_adapter_github::Github;
use mergelint_config::Config;
use mergelint_ports::{ChangeSource, MergedSource, RecordWriter};

#[derive(Debug)]
pub enum Forge {
    Github(Github),
    Command(CommandForge),
}

impl Forge {
    pub fn of(config: &Config) -> Self {
        match &config.forge {
            Some(command) => {
                Self::Command(CommandForge::new(command, &config.prefix, &config.writers))
            }
            None => Self::Github(Github::new("gh", &config.prefix, &config.writers)),
        }
    }

    pub fn changes(&self) -> &dyn ChangeSource {
        match self {
            Self::Github(github) => github,
            Self::Command(command) => command,
        }
    }

    pub fn history(&self) -> &dyn MergedSource {
        match self {
            Self::Github(github) => github,
            Self::Command(command) => command,
        }
    }

    pub fn records(&self) -> &dyn RecordWriter {
        match self {
            Self::Github(github) => github,
            Self::Command(command) => command,
        }
    }
}
