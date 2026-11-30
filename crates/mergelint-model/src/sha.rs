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
