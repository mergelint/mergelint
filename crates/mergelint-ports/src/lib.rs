use mergelint_model::{
    Brief, Change, Delta, FileLines, Found, Likelihood, Moment, Outcome, Question, RuleId, Sha,
};
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError(pub String);

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for SourceError {}

pub trait ChangeSource: fmt::Debug {
    fn change(&self, reference: &str) -> Result<Change, SourceError>;

    fn base(&self, _reference: &str, change: &Change) -> Option<Sha> {
        change.span.as_ref().and_then(|span| span.base.clone())
    }

    fn since(
        &self,
        _reference: &str,
        _change: &Change,
        _earlier: &Sha,
    ) -> Result<Option<Delta>, SourceError> {
        Ok(None)
    }

    fn behind(&self, _reference: &str, _change: &Change) -> Result<u64, SourceError> {
        Err(SourceError(
            "the forge does not say how many commits of the default branch the head lacks"
                .to_owned(),
        ))
    }

    fn lines(&self, _reference: &str, _change: &Change) -> Result<Vec<FileLines>, SourceError> {
        Err(SourceError(
            "the forge does not give the lines a change adds and removes".to_owned(),
        ))
    }
}

pub trait RulesSource: fmt::Debug {
    fn rules(&self) -> Result<Option<String>, SourceError>;
    fn rules_at(&self, commit: &Sha) -> Result<Option<String>, SourceError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub reference: String,
    pub title: String,
    pub change: Result<Change, SourceError>,
    pub merged: Option<Moment>,
    pub landed_as: Option<Sha>,
    pub landed_ci: Option<Outcome>,
}

pub trait MergedSource: fmt::Debug {
    fn merged(&self, limit: usize) -> Result<Vec<Merged>, SourceError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleError(pub String);

impl fmt::Display for OracleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for OracleError {}

pub trait Oracle: fmt::Debug {
    fn likelihood(&self, question: &Question) -> Result<Likelihood, OracleError>;
}

pub trait RuleCommand: fmt::Debug {
    fn judge(&self, rule: &RuleId, command: &str, brief: &Brief<'_>) -> Result<Vec<Found>, String>;
}

pub trait MessageCommand: fmt::Debug {
    fn message(
        &self,
        command: &str,
        brief: &Brief<'_>,
        trailers: &[String],
    ) -> Result<String, String>;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Merging<'a> {
    pub method: Option<&'a str>,
    pub title: Option<Title<'a>>,
    pub message: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Title<'a> {
    Change(&'a str),
    Given(&'a str),
}

impl<'a> Title<'a> {
    pub fn text(self) -> &'a str {
        match self {
            Self::Change(text) | Self::Given(text) => text,
        }
    }
}

pub trait Lander: fmt::Debug {
    fn admits(&self, _reference: &str) -> Result<(), SourceError> {
        Ok(())
    }

    fn takes_message(&self, _reference: &str) -> Result<(), SourceError> {
        Ok(())
    }

    fn land(&self, reference: &str, head: &Sha, merging: &Merging<'_>) -> Result<Sha, SourceError>;

    fn ready(&self, reference: &str, head: &Sha) -> Result<(), SourceError>;
}

pub trait RecordWriter: fmt::Debug {
    fn write(&self, reference: &str, comment: &str) -> Result<Option<String>, SourceError>;
    fn amend(&self, reference: &str, written: &str, comment: &str) -> Result<(), SourceError>;
    fn retire(&self, comments: &[String]) -> Result<(), SourceError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalError(pub String);

impl fmt::Display for LocalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for LocalError {}

pub trait Checkout: fmt::Debug {
    fn head(&self) -> Result<Sha, LocalError>;
    fn clean(&self) -> Result<bool, LocalError>;
    fn tree(&self) -> Result<String, LocalError>;
    fn tree_at(&self, commit: &Sha) -> Result<String, LocalError>;
    fn tree_under(&self, tree: &str, keep: &dyn Fn(&str) -> bool) -> Result<String, LocalError>;
    fn replayed(&self, base_then: &Sha, head_then: &Sha, onto: &Sha) -> Result<String, Unreplayed>;
    fn touched(&self) -> Result<Option<Vec<String>>, LocalError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreplayed {
    Missing(Sha),
    Conflicts,
    Failed(String),
}

pub trait Turn: fmt::Debug {}

pub trait PassCache: fmt::Debug {
    fn passed(&self, tree: &str, name: &str, command: &str) -> bool;
    fn remember(&self, tree: &str, name: &str, command: &str);
    fn turn(&self, tree: &str, name: &str) -> Box<dyn Turn>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub passed: bool,
    pub output: String,
    pub took: u64,
}

pub trait Runner: fmt::Debug {
    fn run(&self, command: &str) -> Result<Ran, LocalError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub assets: Vec<Asset>,
}

pub trait Releases: fmt::Debug {
    fn latest(&self) -> Result<Release, SourceError>;
    fn download(&self, asset: &Asset) -> Result<Vec<u8>, SourceError>;
}

pub trait Installer: fmt::Debug {
    fn install(&self, binary: &[u8], sha256: &str, version: &str) -> Result<String, LocalError>;
}
