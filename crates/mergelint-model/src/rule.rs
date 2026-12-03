use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleId {
    plugin: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidName(pub String);

pub fn is_name(text: &str) -> bool {
    let word = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9'))
    };
    text.split('-').all(word)
}

impl RuleId {
    pub fn new(plugin: &str, name: &str) -> Result<Self, InvalidName> {
        if is_name(plugin) && is_name(name) {
            Ok(Self {
                plugin: plugin.to_owned(),
                name: name.to_owned(),
            })
        } else {
            Err(InvalidName(format!("{plugin}/{name}")))
        }
    }

    pub fn parse(text: &str) -> Result<Self, InvalidName> {
        match text.split_once('/') {
            Some((plugin, name)) => Self::new(plugin, name),
            None => Err(InvalidName(text.to_owned())),
        }
    }

    pub fn plugin(&self) -> &str {
        &self.plugin
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.plugin, self.name)
    }
}

impl fmt::Display for InvalidName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "not lowercase words joined by hyphens, as plugin/name: {}",
            self.0
        )
    }
}

impl Error for InvalidName {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Off,
    Warn,
    Error,
}

impl Severity {
    pub fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Warn => "warn",
            Self::Error => "error",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [Self::Off, Self::Warn, Self::Error]
            .into_iter()
            .find(|severity| severity.word() == word)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Flag(bool),
    Number(i64),
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    Flag,
    Number,
    Text,
}

impl Setting {
    pub fn kind(&self) -> SettingKind {
        match self {
            Self::Flag(_) => SettingKind::Flag,
            Self::Number(_) => SettingKind::Number,
            Self::Text(_) => SettingKind::Text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leeway {
    AtMost(i64),
    Allows(bool),
    Lets(&'static str),
    Holds(&'static str),
}

impl Leeway {
    pub fn kind(self) -> SettingKind {
        match self {
            Self::AtMost(_) => SettingKind::Number,
            Self::Allows(_) => SettingKind::Flag,
            Self::Lets(_) | Self::Holds(_) => SettingKind::Text,
        }
    }

    pub fn unset(self) -> Setting {
        match self {
            Self::AtMost(most) => Setting::Number(most),
            Self::Allows(allows) => Setting::Flag(allows),
            Self::Lets(names) | Self::Holds(names) => Setting::Text(names.to_owned()),
        }
    }

    pub fn settled(self, given: &Setting) -> Setting {
        match (self, given) {
            (Self::AtMost(_), Setting::Number(most)) => Setting::Number((*most).max(0)),
            _ => given.clone(),
        }
    }
}

pub fn names(text: &str) -> Vec<&str> {
    text.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect()
}

impl fmt::Display for SettingKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Flag => "true or false",
            Self::Number => "a whole number",
            Self::Text => "a string",
        })
    }
}

pub type Options = BTreeMap<String, Setting>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    pub rule: RuleId,
    pub severity: Severity,
    pub options: Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Title,
    Body,
    Description,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Demand {
    Heading(String),
    Paths(Vec<String>),
    Approval(Vec<String>),
    Answer {
        ask: String,
        otherwise: String,
        about: Part,
    },
    Command {
        run: String,
        runs: Runs,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runs {
    EveryJudgment,
    AtLanding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredRule {
    pub id: RuleId,
    pub summary: String,
    pub severity: Severity,
    pub when: Vec<String>,
    pub demand: Demand,
}
