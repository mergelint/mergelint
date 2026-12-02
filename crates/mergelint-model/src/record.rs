use crate::*;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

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

    pub fn token(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::PassWithNotes => "PASS+NOTES",
            Self::Fail => "FAIL",
            Self::CannotRun => "cannot-run",
            Self::NotRun => "not-run",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "PASS" => Some(Self::Pass),
            "PASS+NOTES" => Some(Self::PassWithNotes),
            "FAIL" => Some(Self::Fail),
            "cannot-run" => Some(Self::CannotRun),
            "not-run" => Some(Self::NotRun),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordKind {
    Submitted,
    Checks { passed: bool },
    VerifyStarted { from: Option<String> },
    Verdict(Verdict),
    Landed { landed_as: Sha },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidRecord(pub String);

impl fmt::Display for InvalidRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for InvalidRecord {}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scope {
    pub since: Option<Sha>,
    pub depth: Option<String>,
    pub after: Option<Sha>,
    pub replaces: Option<Sha>,
    pub check: Option<String>,
    pub took: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub head: Sha,
    pub checks: Vec<Record>,
    pub verdict: Option<Record>,
    pub replaces: Vec<Sha>,
    pub started: Vec<Record>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub kind: RecordKind,
    pub sha: Sha,
    pub by: Actor,
    pub account: Actor,
    pub comment: Option<String>,
    pub written: Option<Moment>,
    pub scope: Scope,
    pub fields: BTreeMap<String, String>,
}

impl Record {
    pub fn names_who(&self) -> bool {
        self.by != self.account
    }

    pub fn verified(&self) -> bool {
        matches!(
            self.kind,
            RecordKind::Verdict(Verdict::Pass | Verdict::PassWithNotes | Verdict::Fail)
        )
    }
}

impl Record {
    pub fn compose(
        prefix: &str,
        kind: &RecordKind,
        sha: &Sha,
        by: Option<&str>,
        scope: &Scope,
    ) -> String {
        let from = match kind {
            RecordKind::VerifyStarted { from: Some(holder) } => format!(" from={holder}"),
            _ => String::new(),
        };
        let (word, field) = match kind {
            RecordKind::Submitted => ("submit", String::new()),
            RecordKind::VerifyStarted { .. } => ("verify-start", String::new()),
            RecordKind::Checks { passed: true } => ("checks", " result=pass".to_owned()),
            RecordKind::Checks { passed: false } => ("checks", " result=fail".to_owned()),
            RecordKind::Verdict(verdict) => ("verdict", format!(" verdict={}", verdict.token())),
            RecordKind::Landed { landed_as } => ("landed", format!(" as={landed_as}")),
        };
        let by = by.map(|name| format!(" by={name}")).unwrap_or_default();
        let since = scope
            .since
            .as_ref()
            .map(|base| format!(" since={base}"))
            .unwrap_or_default();
        let depth = scope
            .depth
            .as_ref()
            .map(|name| format!(" depth={name}"))
            .unwrap_or_default();
        let after = scope
            .after
            .as_ref()
            .map(|earlier| format!(" after={earlier}"))
            .unwrap_or_default();
        let replaces = scope
            .replaces
            .as_ref()
            .map(|earlier| format!(" replaces={earlier}"))
            .unwrap_or_default();
        let check = scope
            .check
            .as_ref()
            .map(|name| format!(" check={name}"))
            .unwrap_or_default();
        let took = scope
            .took
            .map(|millis| format!(" ms={millis}"))
            .unwrap_or_default();
        format!(
            "{prefix}-{word} sha={sha}{field}{check}{by}{from}{since}{depth}{after}{replaces}{took}"
        )
    }

    pub fn parse(line: &str, prefix: &str, writer: &Actor) -> Option<Result<Self, InvalidRecord>> {
        let (first, rest) = match line.split_once(' ') {
            Some((first, rest)) => (first, Some(rest)),
            None => (line, None),
        };
        let kind = first.strip_prefix(prefix)?.strip_prefix('-')?;
        if !["submit", "checks", "verify-start", "verdict", "landed"].contains(&kind) {
            return None;
        }
        Some(
            pairs(rest)
                .and_then(|pairs| Self::fields(kind, &pairs, writer))
                .map_err(|problem| InvalidRecord(format!("{problem} in the record \"{line}\""))),
        )
    }

    fn fields(kind: &str, pairs: &[(&str, String)], writer: &Actor) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        for (key, value) in pairs {
            if fields.insert(*key, value.as_str()).is_some() {
                return Err(format!("{key} is given twice"));
            }
        }
        let field = |key: &str| fields.get(key).copied().ok_or(format!("{key} is missing"));
        let sha = Sha::parse(field("sha")?).map_err(|invalid| invalid.to_string())?;
        let kind = match kind {
            "submit" => RecordKind::Submitted,
            "verify-start" => RecordKind::VerifyStarted {
                from: match fields.get("from") {
                    Some(holder) if is_agent_name(holder) => Some((*holder).to_owned()),
                    Some(holder) => {
                        return Err(format!(
                            "from={holder} is not a name of letters, digits, hyphens, underscores and dots that does not begin with a hyphen"
                        ));
                    }
                    None => None,
                },
            },
            "checks" => match field("result")? {
                "pass" => RecordKind::Checks { passed: true },
                "fail" => RecordKind::Checks { passed: false },
                other => return Err(format!("result={other} is not pass or fail")),
            },
            "landed" => RecordKind::Landed {
                landed_as: Sha::parse(field("as")?)
                    .map_err(|invalid| format!("as is {invalid}"))?,
            },
            _ => {
                let token = field("verdict")?;
                let verdict = Verdict::parse(token)
                    .ok_or_else(|| format!("verdict={token} is not a verdict"))?;
                RecordKind::Verdict(verdict)
            }
        };
        let by = match fields.get("by") {
            Some(name) if is_agent_name(name) => Actor::Agent((*name).to_owned()),
            Some(name) => {
                return Err(format!(
                    "by={name} is not a name of letters, digits, hyphens, underscores and dots that does not begin with a hyphen"
                ));
            }
            None => writer.clone(),
        };
        let since = match fields.get("since") {
            Some(base) => Some(Sha::parse(base).map_err(|invalid| format!("since is {invalid}"))?),
            None => None,
        };
        let depth = match fields.get("depth") {
            Some(name) if is_name(name) => Some((*name).to_owned()),
            Some(name) => {
                return Err(format!(
                    "depth={name} is not lowercase words joined by hyphens"
                ));
            }
            None => None,
        };
        let check = match (fields.get("check"), &kind) {
            (Some(name), RecordKind::Checks { .. }) if is_name(name) => Some((*name).to_owned()),
            (Some(name), RecordKind::Checks { .. }) => {
                return Err(format!(
                    "check={name} is not lowercase words joined by hyphens"
                ));
            }
            (Some(_), _) => return Err("check= belongs on a checks record".to_owned()),
            (None, _) => None,
        };
        let took = match (fields.get("ms"), &kind) {
            (Some(millis), RecordKind::Checks { .. }) => Some(
                millis
                    .parse::<u64>()
                    .ok()
                    .filter(|_| millis.chars().all(|digit| digit.is_ascii_digit()))
                    .ok_or_else(|| format!("ms={millis} is not a whole number of milliseconds"))?,
            ),
            (Some(_), _) => return Err("ms= belongs on a checks record".to_owned()),
            (None, _) => None,
        };
        Ok(Self {
            kind,
            sha,
            by,
            account: writer.clone(),
            comment: None,
            written: None,
            scope: Scope {
                since,
                depth,
                after: match fields.get("after") {
                    Some(earlier) => {
                        Some(Sha::parse(earlier).map_err(|invalid| format!("after is {invalid}"))?)
                    }
                    None => None,
                },
                replaces: match fields.get("replaces") {
                    Some(earlier) => Some(
                        Sha::parse(earlier).map_err(|invalid| format!("replaces is {invalid}"))?,
                    ),
                    None => None,
                },
                check,
                took,
            },
            fields: fields
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        })
    }
}

fn pairs(rest: Option<&str>) -> Result<Vec<(&str, String)>, String> {
    let mut pairs = Vec::new();
    let Some(mut rest) = rest else {
        return Ok(pairs);
    };
    loop {
        let word = rest.split(' ').next().unwrap_or_default();
        let (key, _) = word
            .split_once('=')
            .filter(|(key, _)| !key.is_empty())
            .ok_or_else(|| format!("\"{word}\" is not key=value"))?;
        let after = &rest[key.len() + 1..];
        let (value, left) = match after.strip_prefix('"') {
            Some(quoted) => unquoted(key, quoted)?,
            None => {
                let end = after.find(' ').unwrap_or(after.len());
                (after[..end].to_owned(), &after[end..])
            }
        };
        if value.is_empty() {
            return Err(format!("\"{word}\" is not key=value"));
        }
        pairs.push((key, value));
        match left.strip_prefix(' ') {
            Some(more) => rest = more,
            None if left.is_empty() => return Ok(pairs),
            None => {
                return Err(format!(
                    "the value of {key} goes on after its closing quote"
                ));
            }
        }
    }
}

fn unquoted<'a>(key: &str, quoted: &'a str) -> Result<(String, &'a str), String> {
    let mut value = String::new();
    let mut letters = quoted.char_indices();
    while let Some((at, letter)) = letters.next() {
        match letter {
            '"' => return Ok((value, &quoted[at + 1..])),
            '\\' => match letters.next() {
                Some((_, escaped @ ('"' | '\\'))) => value.push(escaped),
                _ => {
                    return Err(format!(
                        "the value of {key} has a backslash before neither a quote nor a backslash"
                    ));
                }
            },
            _ => value.push(letter),
        }
    }
    Err(format!(
        "the value of {key} opens a quote and does not close it"
    ))
}
