use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Person(String),
    Agent(String),
}

pub fn is_agent_name(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

impl fmt::Display for Actor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Person(name) | Self::Agent(name) => formatter.write_str(name),
        }
    }
}
