use crate::*;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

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

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Likelihood(Likelihood),
    Found(Vec<Found>),
    LeftForLanding,
}

pub type Answers = BTreeMap<RuleId, Result<Answer, String>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Author,
    Verifier,
    Nobody,
}

impl fmt::Display for Role {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Author => "author",
            Self::Verifier => "verifier",
            Self::Nobody => "nobody",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub message: String,
    pub owed_by: Role,
    pub action: String,
    pub held_by: Option<Actor>,
    pub last: bool,
}

impl Found {
    pub fn author(message: String, action: &str) -> Self {
        Self {
            message,
            owed_by: Role::Author,
            action: action.to_owned(),
            held_by: None,
            last: false,
        }
    }

    pub fn verifier(message: String, action: &str) -> Self {
        Self {
            message,
            owed_by: Role::Verifier,
            action: action.to_owned(),
            held_by: None,
            last: false,
        }
    }

    pub fn nobody(message: String) -> Self {
        Self {
            message,
            owed_by: Role::Nobody,
            action: String::new(),
            held_by: None,
            last: false,
        }
    }

    pub fn held_by(self, holder: Option<&Actor>) -> Self {
        Self {
            held_by: holder.cloned(),
            ..self
        }
    }

    pub fn after_the_rest(self) -> Self {
        Self { last: true, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: RuleId,
    pub severity: Severity,
    pub message: String,
    pub owed_by: Role,
    pub action: String,
    pub held_by: Option<Actor>,
    pub last: bool,
}
