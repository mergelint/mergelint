use mergelint_model::{Change, Likelihood, Question};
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
