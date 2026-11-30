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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Title,
    Body,
    Description,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Demand {
    Heading(String),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(i64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidMoment(pub String);

impl fmt::Display for InvalidMoment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "\"{}\" is not a time such as 2026-11-27T04:15:25Z",
            self.0
        )
    }
}

impl Error for InvalidMoment {}

impl Moment {
    pub fn parse(text: &str) -> Result<Self, InvalidMoment> {
        let invalid = || InvalidMoment(text.to_owned());
        let bytes = text.as_bytes();
        let number = |from: usize, to: usize| -> Result<i64, InvalidMoment> {
            let part = bytes.get(from..to).ok_or_else(invalid)?;
            if part.is_empty() || !part.iter().all(u8::is_ascii_digit) {
                return Err(invalid());
            }
            std::str::from_utf8(part)
                .ok()
                .and_then(|digits| digits.parse().ok())
                .ok_or_else(invalid)
        };
        let at = |index: usize, byte: u8| bytes.get(index) == Some(&byte);
        if !(at(4, b'-')
            && at(7, b'-')
            && (at(10, b'T') || at(10, b't'))
            && at(13, b':')
            && at(16, b':'))
        {
            return Err(invalid());
        }
        let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
        let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days_in_month = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return Err(invalid()),
        };
        if !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 60 {
            return Err(invalid());
        }
        let mut rest = 19;
        if at(rest, b'.') {
            rest += 1;
            let digits = bytes[rest..]
                .iter()
                .take_while(|byte| byte.is_ascii_digit())
                .count();
            if digits == 0 {
                return Err(invalid());
            }
            rest += digits;
        }
        let offset = match bytes.get(rest..) {
            Some(b"Z" | b"z") => 0,
            Some([sign @ (b'+' | b'-'), _, _, b':', _, _]) => {
                let (hours, minutes) = (number(rest + 1, rest + 3)?, number(rest + 4, rest + 6)?);
                if hours > 23 || minutes > 59 {
                    return Err(invalid());
                }
                let minutes = hours * 60 + minutes;
                if *sign == b'+' { minutes } else { -minutes }
            }
            _ => return Err(invalid()),
        };
        let shifted = if month <= 2 { year - 1 } else { year };
        let era = shifted.div_euclid(400);
        let of_era = shifted - era * 400;
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
        let days = era * 146_097 + of_cycle - 719_468;
        Ok(Self(
            days * 86_400 + hour * 3_600 + minute * 60 + second.min(59) - offset * 60,
        ))
    }

    pub fn seconds_since(self, earlier: Self) -> i64 {
        self.0 - earlier.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub writer: Actor,
    pub may_record: bool,
    pub text: String,
    pub id: Option<String>,
    pub on: Option<Sha>,
    pub written: Option<Moment>,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    pub head: Sha,
    pub checks: Vec<Record>,
    pub verdict: Option<Record>,
    pub replaces: Vec<Sha>,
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
        format!("{prefix}-{word} sha={sha}{field}{check}{by}{from}{since}{depth}{after}{replaces}")
    }

    pub fn parse(line: &str, prefix: &str, writer: &Actor) -> Option<Result<Self, InvalidRecord>> {
        let mut words = line.split(' ');
        let kind = words.next()?.strip_prefix(prefix)?.strip_prefix('-')?;
        if !["submit", "checks", "verify-start", "verdict", "landed"].contains(&kind) {
            return None;
        }
        Some(
            Self::fields(kind, words, writer)
                .map_err(|problem| InvalidRecord(format!("{problem} in the record \"{line}\""))),
        )
    }

    fn fields<'a>(
        kind: &str,
        words: impl Iterator<Item = &'a str>,
        writer: &Actor,
    ) -> Result<Self, String> {
        let mut fields = BTreeMap::new();
        for word in words {
            let (key, value) = word
                .split_once('=')
                .filter(|(key, value)| !key.is_empty() && !value.is_empty())
                .ok_or_else(|| format!("\"{word}\" is not key=value"))?;
            if fields.insert(key, value).is_some() {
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
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Depth {
    pub name: String,
    pub only: Vec<String>,
    pub ask: Option<String>,
}

pub const NO_VERDICT: &str = "none";

pub const BUILT_ON_AT_MOST: usize = 10;

pub const REPLACED_AT_MOST: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfounded<'a> {
    Missing(&'a Sha),
    TooDeep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    pub after: Sha,
    pub paths: Vec<String>,
    pub commits: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Since {
    pub after: Sha,
    pub commits: u64,
    pub depth: Option<String>,
    pub ask: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wanted {
    pub depth: Option<String>,
    pub ask: Option<String>,
    pub builds_on_verdicts: bool,
    pub since: Option<Since>,
    pub checks: Vec<String>,
    covering: Vec<String>,
}

impl Wanted {
    pub fn everything() -> Self {
        Self::default()
    }

    pub fn at(depth: &Depth, covering: Vec<String>) -> Self {
        Self {
            depth: Some(depth.name.clone()),
            ask: depth.ask.clone(),
            covering,
            ..Self::default()
        }
    }

    pub fn needs_verdict(&self) -> bool {
        self.depth.as_deref() != Some(NO_VERDICT)
    }

    pub fn covered_at(&self, recorded: Option<&str>) -> bool {
        recorded.is_none_or(|name| self.covering.iter().any(|covering| covering == name))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub head: Sha,
    pub author: Actor,
    pub title: String,
    pub body: String,
    pub paths: Vec<String>,
    pub ci: Vec<CiCheck>,
    pub span: Option<Span>,
    pub proposed: Proposed,
    pub records: Vec<Record>,
    pub rejected: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub base: Option<Sha>,
    pub commits: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
    Pending,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiCheck {
    pub name: String,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pull {
    pub head: Sha,
    pub opened_by: Actor,
    pub title: String,
    pub body: String,
    pub paths: Vec<String>,
    pub ci: Vec<CiCheck>,
    pub span: Option<Span>,
    pub comments: Vec<Comment>,
    pub proposed: Proposed,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Proposed {
    pub draft: bool,
    pub labels: Vec<String>,
    pub into: Option<String>,
    pub default_branch: Option<String>,
}

fn record_lines(text: &str) -> Vec<&str> {
    match text.trim_start().strip_prefix("<!--") {
        Some(rest) => rest
            .split_once("-->")
            .map(|(block, _)| block.lines().map(str::trim).collect())
            .unwrap_or_default(),
        None => text.lines().next().map(str::trim_end).into_iter().collect(),
    }
}

impl Change {
    pub fn last_verified(&self) -> Option<&Sha> {
        self.records
            .iter()
            .rev()
            .filter(|record| record.sha != self.head && record.verified())
            .find(|record| {
                let newest_there = self
                    .verdict_at(&record.sha)
                    .is_some_and(|newest| std::ptr::eq(newest, *record));
                newest_there
                    && self
                        .built_on(record)
                        .is_ok_and(|under| under.len() < BUILT_ON_AT_MOST)
            })
            .map(|record| &record.sha)
    }

    pub fn verdict_at(&self, at: &Sha) -> Option<&Record> {
        self.records
            .iter()
            .rev()
            .find(|record| record.sha == *at && matches!(record.kind, RecordKind::Verdict(_)))
    }

    pub fn built_on<'a>(&'a self, verdict: &'a Record) -> Result<Vec<&'a Record>, Unfounded<'a>> {
        let mut under: Vec<&Record> = Vec::new();
        let mut earlier = verdict.scope.after.as_ref();
        while let Some(at) = earlier {
            if under.len() == BUILT_ON_AT_MOST {
                return Err(Unfounded::TooDeep);
            }
            let Some(found) = self.verdict_at(at).filter(|record| record.verified()) else {
                return Err(Unfounded::Missing(at));
            };
            under.push(found);
            earlier = found.scope.after.as_ref();
        }
        Ok(under)
    }

    pub fn replaced_at(&self, at: &Sha) -> Option<&Sha> {
        self.records
            .iter()
            .rev()
            .filter(|record| record.sha == *at && matches!(record.kind, RecordKind::Checks { .. }))
            .find_map(|record| record.scope.replaces.as_ref())
    }

    fn checks_passed(&self) -> bool {
        self.records
            .iter()
            .rev()
            .find_map(|record| match record.kind {
                RecordKind::Checks { passed } if record.sha == self.head => Some(passed),
                _ => None,
            })
            .unwrap_or(false)
    }

    fn replaced(&self) -> Vec<Sha> {
        let mut replayed: Vec<Sha> = Vec::new();
        let mut newest = self.head.clone();
        while replayed.len() < REPLACED_AT_MOST {
            match self.replaced_at(&newest).cloned() {
                Some(earlier) if earlier != self.head && !replayed.contains(&earlier) => {
                    replayed.push(earlier.clone());
                    newest = earlier;
                }
                _ => break,
            }
        }
        replayed
    }

    pub fn evidence(&self, carries: bool) -> Evidence {
        let replaces = self.replaced();
        let carried = carries && self.checks_passed();
        let counted = |at: &Sha| *at == self.head || (carried && replaces.contains(at));
        let verdict = self
            .records
            .iter()
            .rev()
            .find(|record| matches!(record.kind, RecordKind::Verdict(_)) && counted(&record.sha))
            .cloned();
        let mut checks: Vec<Record> = Vec::new();
        for record in self.records.iter().filter(|record| {
            record.sha == self.head && matches!(record.kind, RecordKind::Checks { .. })
        }) {
            checks.retain(|kept| kept.scope.check != record.scope.check);
            checks.push(record.clone());
        }
        Evidence {
            head: self.head.clone(),
            checks,
            verdict,
            replaces,
        }
    }

    pub fn carrying(mut self) -> Self {
        if !self.checks_passed() {
            return self;
        }
        let replayed = self.replaced();
        for record in &mut self.records {
            if matches!(record.kind, RecordKind::Verdict(_)) && replayed.contains(&record.sha) {
                record.sha = self.head.clone();
            }
        }
        self
    }

    pub fn verifying(&self) -> Option<&Actor> {
        let mut holder: Option<&Actor> = None;
        for record in self.records.iter().filter(|record| record.sha == self.head) {
            match &record.kind {
                RecordKind::Verdict(_) => holder = None,
                RecordKind::VerifyStarted { from } => {
                    let takes_over = from.as_deref().is_some_and(|from| {
                        holder.is_some_and(|holder| holder.to_string() == from)
                    });
                    if holder.is_none() || takes_over {
                        holder = Some(&record.by);
                    }
                }
                RecordKind::Submitted | RecordKind::Checks { .. } | RecordKind::Landed { .. } => {}
            }
        }
        holder
    }

    pub fn assemble(pull: Pull, prefix: &str) -> Self {
        let mut records = Vec::new();
        let mut rejected = Vec::new();
        for comment in &pull.comments {
            for line in record_lines(&comment.text) {
                match Record::parse(line, prefix, &comment.writer) {
                    Some(_) if !comment.may_record => rejected.push(format!(
                        "{} may not write records here, so this one does not count: \"{line}\"",
                        comment.writer
                    )),
                    Some(Ok(record)) if comment.on.as_ref().is_some_and(|on| *on != record.sha) => {
                    }
                    Some(Ok(record)) => records.push(Record {
                        comment: comment.id.clone(),
                        written: comment.written,
                        ..record
                    }),
                    Some(Err(invalid)) => rejected.push(invalid.0),
                    None => {}
                }
            }
        }
        let author = records
            .iter()
            .rev()
            .find(|record| record.kind == RecordKind::Submitted)
            .map_or(pull.opened_by, |record| record.by.clone());
        Self {
            head: pull.head,
            author,
            title: pull.title.replace("\r\n", "\n"),
            body: pull.body.replace("\r\n", "\n"),
            paths: pull.paths,
            ci: pull.ci,
            span: pull.span,
            proposed: pull.proposed,
            records,
            rejected,
        }
    }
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

    fn person(name: &str) -> Actor {
        Actor::Person(name.to_owned())
    }

    fn parsed(line: &str) -> Option<Result<Record, InvalidRecord>> {
        Record::parse(line, "mergelint", &person("octo"))
    }

    #[test]
    fn a_record_is_a_kind_a_full_hash_and_who_it_is_by() {
        let sha = "b".repeat(40);
        let verdict = parsed(&format!(
            "mergelint-verdict sha={sha} verdict=PASS+NOTES by=verifier evidence=notes.md"
        ));
        assert_eq!(
            verdict,
            Some(Ok(Record {
                kind: RecordKind::Verdict(Verdict::PassWithNotes),
                sha: Sha::parse(&sha).unwrap(),
                by: Actor::Agent("verifier".to_owned()),
                account: person("octo"),
                comment: None,
                written: None,
                scope: Scope::default(),
            }))
        );
        let kinds = [
            ("submit", RecordKind::Submitted),
            ("verify-start", RecordKind::VerifyStarted { from: None }),
            ("checks result=pass", RecordKind::Checks { passed: true }),
            ("checks result=fail", RecordKind::Checks { passed: false }),
            (
                "verdict verdict=cannot-run",
                RecordKind::Verdict(Verdict::CannotRun),
            ),
        ];
        for (words, kind) in kinds {
            let (name, rest) = words.split_once(' ').unwrap_or((words, ""));
            let record = parsed(format!("mergelint-{name} sha={sha} {rest}").trim_end());
            let record = record.unwrap_or_else(|| panic!("{words}"));
            let record = record.unwrap_or_else(|invalid| panic!("{invalid}"));
            assert_eq!((record.kind, record.by), (kind, person("octo")));
        }
    }

    #[test]
    fn a_composed_record_reads_back_as_what_was_composed() {
        let sha = Sha::parse(&"c".repeat(40)).unwrap();
        let kinds = [
            RecordKind::Submitted,
            RecordKind::VerifyStarted { from: None },
            RecordKind::VerifyStarted {
                from: Some("verifier-a".to_owned()),
            },
            RecordKind::Checks { passed: true },
            RecordKind::Checks { passed: false },
            RecordKind::Verdict(Verdict::Pass),
            RecordKind::Verdict(Verdict::PassWithNotes),
            RecordKind::Verdict(Verdict::Fail),
            RecordKind::Verdict(Verdict::CannotRun),
            RecordKind::Verdict(Verdict::NotRun),
            RecordKind::Landed {
                landed_as: Sha::parse(&"e".repeat(40)).unwrap(),
            },
        ];
        let base = Sha::parse(&"a".repeat(40)).unwrap();
        let scopes = [
            Scope::default(),
            Scope {
                since: Some(base.clone()),
                ..Scope::default()
            },
            Scope {
                depth: Some("light".to_owned()),
                ..Scope::default()
            },
            Scope {
                since: Some(base.clone()),
                depth: Some("full-and-slow".to_owned()),
                after: Some(base.clone()),
                replaces: Some(base.clone()),
                check: None,
            },
        ];
        for kind in kinds {
            for by in [None, Some("verifier")] {
                for scope in &scopes {
                    let line = Record::compose("acme", &kind, &sha, by, scope);
                    let read = Record::parse(&line, "acme", &person("octo"))
                        .unwrap()
                        .unwrap();
                    let expected = by.map_or(person("octo"), |name| Actor::Agent(name.to_owned()));
                    assert_eq!(
                        (read.kind, read.sha, read.by, &read.scope),
                        (kind.clone(), sha.clone(), expected, scope)
                    );
                }
            }
        }
        assert_eq!(
            Record::compose(
                "mergelint",
                &RecordKind::Checks { passed: true },
                &sha,
                None,
                &Scope::default()
            ),
            format!("mergelint-checks sha={sha} result=pass")
        );
        assert_eq!(
            Record::compose(
                "mergelint",
                &RecordKind::VerifyStarted {
                    from: Some("verifier-a".to_owned())
                },
                &sha,
                Some("verifier-b"),
                &Scope::default()
            ),
            format!("mergelint-verify-start sha={sha} by=verifier-b from=verifier-a")
        );
        assert_eq!(
            Record::compose(
                "mergelint",
                &RecordKind::Verdict(Verdict::Pass),
                &sha,
                Some("verifier"),
                &scopes[3]
            ),
            format!(
                "mergelint-verdict sha={sha} verdict=PASS by=verifier since={base} depth=full-and-slow after={base} replaces={base}"
            )
        );
    }

    #[test]
    fn an_agents_name_is_letters_digits_hyphens_underscores_and_dots() {
        for name in ["verifier", "codex-2", "claude_opus.1", "A"] {
            assert!(is_agent_name(name), "{name}");
        }
        for name in ["", "two words", "a=b", "who?", "名前"] {
            assert!(!is_agent_name(name), "{name}");
        }
    }

    #[test]
    fn a_line_that_is_not_a_record_is_left_alone() {
        for line in [
            "",
            "Looks good to me.",
            "mergelint-style is nice",
            "other-verdict sha=x",
        ] {
            assert_eq!(parsed(line), None, "{line}");
        }
    }

    #[test]
    fn a_record_that_does_not_hold_together_says_why() {
        let sha = "b".repeat(40);
        let cases = [
            (
                "mergelint-verdict verdict=PASS".to_owned(),
                "sha is missing",
            ),
            (
                "mergelint-verdict sha=abc1234 verdict=PASS".to_owned(),
                "not a full lowercase commit hash",
            ),
            (format!("mergelint-verdict sha={sha}"), "verdict is missing"),
            (
                format!("mergelint-verdict sha={sha} verdict=pass"),
                "verdict=pass is not a verdict",
            ),
            (
                format!("mergelint-checks sha={sha} result=ok"),
                "result=ok is not pass or fail",
            ),
            (
                format!("mergelint-submit sha={sha} sha={sha}"),
                "sha is given twice",
            ),
            (
                format!("mergelint-checks sha={sha} result=pass since=abc1234"),
                "since is not a full lowercase commit hash",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS depth=Light"),
                "depth=Light is not lowercase words joined by hyphens",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS after=HEAD~2"),
                "after is not a full lowercase commit hash",
            ),
            (
                format!("mergelint-checks sha={sha} result=pass replaces=HEAD~1"),
                "replaces is not a full lowercase commit hash",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS by=a/b"),
                "by=a/b is not a name of letters, digits, hyphens, underscores and dots",
            ),
            (
                format!("mergelint-verify-start sha={sha} by=b from=a/b"),
                "from=a/b is not a name of letters, digits, hyphens, underscores and dots",
            ),
            (
                format!("mergelint-submit sha={sha}  by=worker"),
                "\"\" is not key=value",
            ),
            (
                format!("mergelint-submit sha={sha} by="),
                "\"by=\" is not key=value",
            ),
        ];
        for (line, problem) in cases {
            let invalid = parsed(&line).unwrap().unwrap_err();
            assert!(invalid.0.starts_with(problem), "{invalid}");
            assert!(
                invalid.0.ends_with(&format!("in the record \"{line}\"")),
                "{invalid}"
            );
        }
    }

    fn assembled(comments: &[(&str, String)]) -> Change {
        let comments: Vec<Comment> = comments
            .iter()
            .enumerate()
            .map(|(index, (writer, text))| Comment {
                writer: person(writer),
                may_record: *writer != "passerby",
                text: text.clone(),
                id: Some(format!("c{index}")),
                on: None,
                written: i64::try_from(index).ok().map(Moment),
            })
            .collect();
        let pull = Pull {
            head: Sha::parse(&"b".repeat(40)).unwrap(),
            opened_by: person("octo"),
            title: "title".to_owned(),
            body: "body".to_owned(),
            paths: vec!["src/list.rs".to_owned()],
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            comments,
        };
        Change::assemble(pull, "mergelint")
    }

    #[test]
    fn the_records_a_judgment_reads_are_the_newest_at_the_head_and_carried_ones_only_where_verdicts_carry()
     {
        let head = "b".repeat(40);
        let earlier = "a".repeat(40);
        let comments = |evidence: &Evidence| -> (Vec<Option<String>>, Option<Option<String>>) {
            (
                evidence
                    .checks
                    .iter()
                    .map(|record| record.comment.clone())
                    .collect(),
                evidence
                    .verdict
                    .as_ref()
                    .map(|record| record.comment.clone()),
            )
        };
        let c = |index: usize| Some(format!("c{index}"));
        let carried = assembled(&[
            (
                "octo",
                format!("mergelint-verdict sha={earlier} verdict=PASS by=v1"),
            ),
            ("octo", format!("mergelint-checks sha={head} result=fail")),
            (
                "octo",
                format!("mergelint-checks sha={head} result=pass check=rust"),
            ),
            (
                "octo",
                format!("mergelint-checks sha={head} result=pass replaces={earlier}"),
            ),
        ]);
        let evidence = carried.evidence(true);
        assert_eq!(comments(&evidence), (vec![c(2), c(3)], Some(c(0))));
        assert_eq!(evidence.replaces, [Sha::parse(&earlier).unwrap()]);
        assert_eq!(comments(&carried.evidence(false)), (vec![c(2), c(3)], None));
        let failing = assembled(&[
            (
                "octo",
                format!("mergelint-verdict sha={earlier} verdict=PASS by=v1"),
            ),
            (
                "octo",
                format!("mergelint-checks sha={head} result=pass replaces={earlier}"),
            ),
            ("octo", format!("mergelint-checks sha={head} result=fail")),
        ]);
        assert_eq!(comments(&failing.evidence(true)), (vec![c(2)], None));
        let twice = assembled(&[
            (
                "octo",
                format!("mergelint-verdict sha={head} verdict=FAIL by=v1"),
            ),
            (
                "octo",
                format!("mergelint-verdict sha={head} verdict=PASS by=v2"),
            ),
        ]);
        assert_eq!(comments(&twice.evidence(false)), (Vec::new(), Some(c(1))));
    }

    #[test]
    fn a_checks_record_may_name_the_one_check_it_is_about_and_no_other_record_may() {
        let sha = Sha::parse(&"b".repeat(40)).unwrap();
        let about = Scope {
            check: Some("mac-ui".to_owned()),
            ..Scope::default()
        };
        let line = Record::compose(
            "acme",
            &RecordKind::Checks { passed: true },
            &sha,
            None,
            &about,
        );
        assert_eq!(
            line,
            format!(
                "acme-checks sha={} result=pass check=mac-ui",
                "b".repeat(40)
            )
        );
        let read = Record::parse(&line, "acme", &person("octo"))
            .unwrap()
            .unwrap();
        assert_eq!(read.scope.check.as_deref(), Some("mac-ui"));
        let refused = |line: String| {
            let said = Record::parse(&line, "acme", &person("octo"))
                .unwrap()
                .unwrap_err()
                .0;
            said.split(" in the record")
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(
            refused(format!(
                "acme-checks sha={} result=pass check=Mac_UI",
                "b".repeat(40)
            )),
            "check=Mac_UI is not lowercase words joined by hyphens"
        );
        assert_eq!(
            refused(format!(
                "acme-verdict sha={} verdict=PASS check=mac-ui",
                "b".repeat(40)
            )),
            "check= belongs on a checks record"
        );
    }

    #[test]
    fn a_time_is_read_as_seconds_since_1970_in_utc() {
        let read = |text: &str| Moment::parse(text).map(|moment| moment.0);
        assert_eq!(read("1970-01-01T00:00:00Z"), Ok(0));
        assert_eq!(read("2026-11-27T04:15:25Z"), Ok(1_795_752_925));
        assert_eq!(read("2026-11-27T13:15:25+09:00"), Ok(1_795_752_925));
        assert_eq!(read("2026-11-26T23:15:25-05:00"), Ok(1_795_752_925));
        assert_eq!(read("2026-11-27T04:15:25.123Z"), Ok(1_795_752_925));
        assert_eq!(read("2024-02-29T00:00:00Z"), Ok(1_709_164_800));
        assert_eq!(read("2000-03-01T00:00:00Z"), Ok(951_868_800));
        assert_eq!(read("1969-12-31T23:59:59Z"), Ok(-1));
        for wrong in [
            "",
            "2026-11-27",
            "2026-11-27 04:15:25Z",
            "2026-11-27T04:15:25",
            "2026-13-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2026-11-31T00:00:00Z",
            "2026-11-27T24:00:00Z",
            "2026-11-27T04:60:00Z",
            "2026-11-27T04:15:25.Z",
            "2026-11-27T04:15:25+0900",
            "2026-11-27T04:15:25+24:00",
            "2026-11-27T04:15:25Zjunk",
            "２026-11-27T04:15:25Z",
            "+026-11-27T04:15:25Z",
        ] {
            assert_eq!(read(wrong), Err(InvalidMoment(wrong.to_owned())), "{wrong}");
        }
        assert_eq!(Moment(100).seconds_since(Moment(40)), 60);
    }

    #[test]
    fn a_record_keeps_the_time_its_comment_was_written() {
        let head = "b".repeat(40);
        let change = assembled(&[
            ("octo", format!("mergelint-checks sha={head} result=pass")),
            (
                "hubot",
                format!("mergelint-verdict sha={head} verdict=PASS"),
            ),
        ]);
        let written: Vec<Option<Moment>> =
            change.records.iter().map(|record| record.written).collect();
        assert_eq!(written, [Some(Moment(0)), Some(Moment(1))]);
    }

    #[test]
    fn a_record_in_a_comment_written_on_a_commit_counts_only_when_it_is_about_that_commit() {
        let (head, earlier) = ("b".repeat(40), "a".repeat(40));
        let on_earlier = |text: String| Comment {
            writer: person("hubot"),
            may_record: true,
            text,
            id: None,
            on: Sha::parse(&earlier).ok(),
            written: None,
        };
        let pull = Pull {
            head: Sha::parse(&head).unwrap(),
            opened_by: person("octo"),
            title: "title".to_owned(),
            body: "body".to_owned(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            comments: vec![
                on_earlier(format!("mergelint-verdict sha={earlier} verdict=FAIL")),
                on_earlier(format!(
                    "mergelint-verdict sha={head} verdict=PASS\n\nAs said at sha={earlier}."
                )),
                on_earlier("mergelint-verdict sha=short verdict=PASS".to_owned()),
            ],
        };
        let change = Change::assemble(pull, "mergelint");
        let kept: Vec<(&RecordKind, &str)> = change
            .records
            .iter()
            .map(|record| (&record.kind, record.sha.as_str()))
            .collect();
        assert_eq!(
            kept,
            [(&RecordKind::Verdict(Verdict::Fail), earlier.as_str())]
        );
        assert_eq!(change.rejected.len(), 1, "{:?}", change.rejected);
    }

    #[test]
    fn a_change_takes_its_records_from_the_first_line_of_each_comment() {
        let sha = "b".repeat(40);
        let change = assembled(&[
            ("octo", "Thanks!".to_owned()),
            (
                "octo",
                format!("mergelint-checks sha={sha} result=pass\r\n\r\nAll green."),
            ),
            (
                "octo",
                format!("See below.\nmergelint-verdict sha={sha} verdict=PASS"),
            ),
            ("hubot", format!("mergelint-verdict sha={sha} verdict=FAIL")),
            (
                "hubot",
                "mergelint-verdict sha=short verdict=PASS".to_owned(),
            ),
        ]);
        let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
        assert_eq!(
            kinds,
            [
                &RecordKind::Checks { passed: true },
                &RecordKind::Verdict(Verdict::Fail)
            ]
        );
        assert_eq!(change.records[1].by, person("hubot"));
        let sources: Vec<Option<&str>> = change
            .records
            .iter()
            .map(|record| record.comment.as_deref())
            .collect();
        assert_eq!(sources, [Some("c1"), Some("c3")]);
        assert_eq!(change.rejected.len(), 1);
        assert_eq!(change.author, person("octo"));
    }

    #[test]
    fn records_may_sit_in_a_leading_html_comment_where_people_do_not_see_them() {
        let sha = "b".repeat(40);
        let change = assembled(&[
            (
                "octo",
                format!(
                    "<!--\nmergelint-submit sha={sha} by=worker\nmergelint-checks sha={sha} result=pass\n-->\n### Checks passed\n\nmergelint-verdict sha={sha} verdict=PASS"
                ),
            ),
            (
                "hubot",
                format!("<!-- mergelint-verdict sha={sha} verdict=FAIL -->\n### Verdict"),
            ),
            ("hubot", "<!-- just a note -->\nHello.".to_owned()),
            (
                "hubot",
                "<!--\nmergelint-verdict sha=short verdict=PASS\n-->".to_owned(),
            ),
            (
                "hubot",
                format!("<!-- mergelint-verdict sha={sha} verdict=PASS"),
            ),
        ]);
        let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
        assert_eq!(
            kinds,
            [
                &RecordKind::Submitted,
                &RecordKind::Checks { passed: true },
                &RecordKind::Verdict(Verdict::Fail)
            ]
        );
        assert_eq!(change.author, Actor::Agent("worker".to_owned()));
        assert_eq!(change.rejected.len(), 1);
    }

    #[test]
    fn a_record_from_someone_who_may_not_write_records_does_not_count() {
        let sha = "b".repeat(40);
        let pass = format!("mergelint-verdict sha={sha} verdict=PASS by=verifier");
        let change = assembled(&[
            ("passerby", pass.clone()),
            ("passerby", format!("mergelint-submit sha={sha} by=someone")),
            ("passerby", "Nice work!".to_owned()),
        ]);
        assert!(change.records.is_empty());
        assert_eq!(change.author, person("octo"));
        assert_eq!(change.rejected.len(), 2);
        assert_eq!(
            change.rejected[0],
            format!("passerby may not write records here, so this one does not count: \"{pass}\"")
        );
    }

    #[test]
    fn the_newest_submit_record_names_the_author_instead_of_the_account() {
        let sha = "b".repeat(40);
        let change = assembled(&[
            ("octo", format!("mergelint-submit sha={sha} by=first")),
            ("octo", format!("mergelint-submit sha={sha} by=worker")),
        ]);
        assert_eq!(change.author, Actor::Agent("worker".to_owned()));
    }

    #[test]
    fn only_pass_and_pass_with_notes_pass() {
        let passing = [Verdict::Pass, Verdict::PassWithNotes];
        let failing = [Verdict::Fail, Verdict::CannotRun, Verdict::NotRun];
        assert!(passing.into_iter().all(Verdict::passes));
        assert!(!failing.into_iter().any(Verdict::passes));
    }
    #[test]
    fn whoever_started_first_is_verifying_until_a_verdict_or_a_take_over_from_them() {
        let head = Sha::parse(&"b".repeat(40)).unwrap();
        let elsewhere = Sha::parse(&"a".repeat(40)).unwrap();
        let record = |kind: RecordKind, by: &str, sha: &Sha| Record {
            kind,
            sha: sha.clone(),
            by: Actor::Agent(by.to_owned()),
            account: person("octo"),
            comment: None,
            written: None,
            scope: Scope::default(),
        };
        let start = |by: &str, from: Option<&str>| {
            record(
                RecordKind::VerifyStarted {
                    from: from.map(str::to_owned),
                },
                by,
                &head,
            )
        };
        let verdict = || record(RecordKind::Verdict(Verdict::Fail), "a", &head);
        let cases: Vec<(Vec<Record>, Option<&str>)> = vec![
            (vec![], None),
            (vec![start("a", None)], Some("a")),
            (vec![start("a", None), start("b", None)], Some("a")),
            (vec![start("a", None), start("b", Some("a"))], Some("b")),
            (vec![start("a", None), start("b", Some("c"))], Some("a")),
            (
                vec![
                    start("a", None),
                    start("b", Some("a")),
                    start("c", Some("a")),
                ],
                Some("b"),
            ),
            (vec![start("b", Some("a"))], Some("b")),
            (vec![start("a", None), verdict()], None),
            (
                vec![start("a", None), verdict(), start("b", None)],
                Some("b"),
            ),
            (
                vec![record(
                    RecordKind::VerifyStarted { from: None },
                    "a",
                    &elsewhere,
                )],
                None,
            ),
            (
                vec![
                    start("a", None),
                    record(RecordKind::Verdict(Verdict::Pass), "a", &elsewhere),
                    record(RecordKind::Checks { passed: true }, "w", &head),
                    record(RecordKind::Submitted, "w", &head),
                ],
                Some("a"),
            ),
        ];
        for (records, holder) in cases {
            let change = Change {
                head: head.clone(),
                author: person("octo"),
                title: String::new(),
                body: String::new(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                records: records.clone(),
                rejected: Vec::new(),
            };
            assert_eq!(
                change.verifying().map(Actor::to_string).as_deref(),
                holder,
                "{records:?}"
            );
        }
    }
    #[test]
    fn a_verdict_is_carried_onto_a_head_that_passed_its_checks_and_replaces_its_commit() {
        let sha = |letter: &str| Sha::parse(&letter.repeat(40)).unwrap();
        let (head, second, first) = (sha("b"), sha("c"), sha("d"));
        let record = |kind: RecordKind, at: &Sha, replaces: Option<&Sha>| Record {
            kind,
            sha: at.clone(),
            by: Actor::Agent("someone".to_owned()),
            account: person("octo"),
            comment: None,
            written: None,
            scope: Scope {
                replaces: replaces.cloned(),
                ..Scope::default()
            },
        };
        let verdict = |at: &Sha| record(RecordKind::Verdict(Verdict::Pass), at, None);
        let checks = |passed: bool, at: &Sha, replaces: Option<&Sha>| {
            record(RecordKind::Checks { passed }, at, replaces)
        };
        let cases: Vec<(Vec<Record>, bool)> = vec![
            (
                vec![verdict(&first), checks(true, &head, Some(&first))],
                true,
            ),
            (vec![verdict(&first), checks(true, &head, None)], false),
            (
                vec![verdict(&first), checks(true, &head, Some(&second))],
                false,
            ),
            (
                vec![verdict(&first), checks(false, &head, Some(&first))],
                false,
            ),
            (vec![verdict(&first)], false),
            (
                vec![
                    verdict(&first),
                    checks(true, &head, Some(&first)),
                    checks(true, &head, None),
                ],
                true,
            ),
            (
                vec![
                    verdict(&first),
                    checks(true, &head, Some(&first)),
                    checks(false, &head, None),
                ],
                false,
            ),
            (
                vec![
                    verdict(&first),
                    checks(false, &second, Some(&first)),
                    checks(true, &head, Some(&second)),
                ],
                true,
            ),
            (
                vec![
                    verdict(&first),
                    checks(true, &second, None),
                    checks(true, &head, Some(&second)),
                ],
                false,
            ),
            (
                vec![
                    verdict(&first),
                    checks(true, &first, Some(&head)),
                    checks(true, &head, Some(&first)),
                ],
                true,
            ),
        ];
        for (records, carried) in cases {
            let change = Change {
                head: head.clone(),
                author: person("octo"),
                title: String::new(),
                body: String::new(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                records: records.clone(),
                rejected: Vec::new(),
            }
            .carrying();
            assert_eq!(change.records[0].sha == head, carried, "{records:?}");
            assert_eq!(change.records[1..], records[1..]);
        }
        let mut long: Vec<Record> = vec![verdict(&sha("0"))];
        let chain: Vec<Sha> = "0123456789a".chars().map(|c| sha(&c.to_string())).collect();
        for pair in chain.windows(2) {
            long.push(checks(true, &pair[1], Some(&pair[0])));
        }
        long.push(checks(true, &head, Some(&chain[10])));
        let too_far = Change {
            head: head.clone(),
            author: person("octo"),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            records: long,
            rejected: Vec::new(),
        }
        .carrying();
        assert_ne!(too_far.records[0].sha, head);
    }

    #[test]
    fn the_last_verified_commit_is_the_newest_other_commit_whose_verdict_can_be_built_on() {
        let sha = |letter: &str| Sha::parse(&letter.repeat(40)).unwrap();
        let record = |verdict: Verdict, at: &str| Record {
            kind: RecordKind::Verdict(verdict),
            sha: sha(at),
            by: Actor::Agent("verifier".to_owned()),
            account: person("octo"),
            comment: None,
            written: None,
            scope: Scope::default(),
        };
        let after = |mut verdict: Record, earlier: &str| {
            verdict.scope.after = Some(sha(earlier));
            verdict
        };
        let cases: Vec<(Vec<Record>, Option<&str>)> = vec![
            (vec![], None),
            (vec![record(Verdict::Pass, "b")], None),
            (vec![record(Verdict::Fail, "a")], Some("a")),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    record(Verdict::PassWithNotes, "a"),
                ],
                Some("a"),
            ),
            (
                vec![record(Verdict::Pass, "c"), record(Verdict::NotRun, "a")],
                Some("c"),
            ),
            (vec![record(Verdict::CannotRun, "a")], None),
            (
                vec![record(Verdict::Fail, "a"), record(Verdict::Pass, "b")],
                Some("a"),
            ),
            (
                vec![record(Verdict::Pass, "a"), record(Verdict::NotRun, "a")],
                None,
            ),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    record(Verdict::Pass, "a"),
                    record(Verdict::CannotRun, "a"),
                ],
                Some("c"),
            ),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    after(record(Verdict::Pass, "a"), "d"),
                ],
                Some("c"),
            ),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    after(record(Verdict::Pass, "a"), "c"),
                ],
                Some("a"),
            ),
        ];
        for (records, expected) in cases {
            let change = Change {
                head: sha("b"),
                author: person("octo"),
                title: String::new(),
                body: String::new(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                records: records.clone(),
                rejected: Vec::new(),
            };
            assert_eq!(
                change.last_verified().map(Sha::as_str),
                expected.map(|letter| letter.repeat(40)).as_deref(),
                "{records:?}"
            );
        }
    }
}
