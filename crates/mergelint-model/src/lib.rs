use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sha(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidSha(pub String);

impl Sha {
    pub fn parse(text: &str) -> Result<Self, InvalidSha> {
        let full = matches!(text.len(), 40 | 64);
        let hex = text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        if full && hex {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidSha(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sha {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl fmt::Display for InvalidSha {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "not a full lowercase commit hash: {}", self.0)
    }
}

impl Error for InvalidSha {}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Off,
    Warn,
    Error,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Person(String),
    Agent(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    PassWithNotes,
    Fail,
    CannotRun,
    NotRun,
}

impl Verdict {
    pub fn passes(self) -> bool {
        matches!(self, Self::Pass | Self::PassWithNotes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordKind {
    ChecksPassed,
    VerifyStarted,
    Verdict(Verdict),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub kind: RecordKind,
    pub sha: Sha,
    pub by: Actor,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub head: Sha,
    pub author: Actor,
    pub title: String,
    pub body: String,
    pub records: Vec<Record>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Likelihood(u16);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidLikelihood(pub String);

impl Likelihood {
    pub fn from_probability(probability: f64) -> Result<Self, InvalidLikelihood> {
        if (0.0..=1.0).contains(&probability) {
            Ok(Self((probability * 1000.0).round() as u16))
        } else {
            Err(InvalidLikelihood(probability.to_string()))
        }
    }

    pub fn holds(self) -> bool {
        self.0 >= 700
    }

    pub fn fails(self) -> bool {
        self.0 <= 300
    }
}

impl fmt::Display for Likelihood {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{:03}", self.0 / 1000, self.0 % 1000)
    }
}

impl fmt::Display for InvalidLikelihood {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "not a probability from 0 to 1: {}", self.0)
    }
}

impl Error for InvalidLikelihood {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub rule: RuleId,
    pub ask: String,
    pub state: String,
}

pub type Answers = BTreeMap<RuleId, Likelihood>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: RuleId,
    pub severity: Severity,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sha_is_a_full_lowercase_hash() {
        let sha1 = "a".repeat(40);
        let sha256 = "0123456789abcdef".repeat(4);
        assert_eq!(Sha::parse(&sha1).unwrap().as_str(), sha1);
        assert!(Sha::parse(&sha256).is_ok());
        for refused in [
            "",
            "abc1234",
            &"A".repeat(40),
            &"g".repeat(40),
            &"a".repeat(41),
        ] {
            assert_eq!(Sha::parse(refused), Err(InvalidSha(refused.to_owned())));
        }
    }

    #[test]
    fn a_rule_id_is_a_plugin_and_a_name() {
        let id = RuleId::parse("pstack/author-not-verifier").unwrap();
        assert_eq!((id.plugin(), id.name()), ("pstack", "author-not-verifier"));
        assert_eq!(id.to_string(), "pstack/author-not-verifier");
        for refused in [
            "",
            "pstack",
            "/name",
            "pstack/",
            "Pstack/name",
            "a/b/c",
            "a/-b",
            "a/b--c",
            "a/b_c",
        ] {
            assert!(RuleId::parse(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_likelihood_is_a_probability_and_only_its_ends_decide() {
        let at = |probability: f64| Likelihood::from_probability(probability).unwrap();
        assert!(at(0.7).holds() && at(1.0).holds() && !at(0.699).holds());
        assert!(at(0.3).fails() && at(0.0).fails() && !at(0.301).fails());
        assert_eq!(at(0.98).to_string(), "0.980");
        assert_eq!(at(1.0).to_string(), "1.000");
        for refused in [-0.1, 1.1, f64::NAN] {
            assert!(Likelihood::from_probability(refused).is_err());
        }
    }

    #[test]
    fn only_pass_and_pass_with_notes_pass() {
        let passing = [Verdict::Pass, Verdict::PassWithNotes];
        let failing = [Verdict::Fail, Verdict::CannotRun, Verdict::NotRun];
        assert!(passing.into_iter().all(Verdict::passes));
        assert!(!failing.into_iter().any(Verdict::passes));
    }
}
