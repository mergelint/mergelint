use crate::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub writer: Actor,
    pub may_record: bool,
    pub text: String,
    pub id: Option<String>,
    pub on: Option<Sha>,
    pub written: Option<Moment>,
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
    pub loosens: Vec<String>,
    pub records: Vec<Record>,
    pub rejected: Vec<String>,
    pub lines: Option<Result<Vec<FileLines>, String>>,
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
    pub onto: Option<Sha>,
    pub approvals: Vec<Approval>,
    pub from_outside: bool,
    pub behind: Option<Result<u64, String>>,
    pub state: State,
    pub number: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Open,
    Closed,
    Merged,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Merged => "merged",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [Self::Open, Self::Closed, Self::Merged]
            .into_iter()
            .find(|state| state.word() == word)
    }
}

impl Outcome {
    pub fn word(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Pending => "pending",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [Self::Passed, Self::Failed, Self::Pending]
            .into_iter()
            .find(|outcome| outcome.word() == word)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub by: String,
    pub at: Sha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Brief<'a> {
    pub head: &'a Sha,
    pub author: &'a Actor,
    pub title: &'a str,
    pub body: &'a str,
    pub paths: &'a [String],
    pub span: Option<&'a Span>,
    pub ci: &'a [CiCheck],
    pub records: &'a [Record],
    pub draft: bool,
    pub labels: &'a [String],
    pub into: Option<&'a str>,
    pub default_branch: Option<&'a str>,
    pub onto: Option<&'a Sha>,
    pub number: Option<u64>,
    pub state: State,
}

impl Brief<'_> {
    pub fn differs(&self, other: &Brief<'_>) -> Vec<&'static str> {
        let Brief {
            head,
            author,
            title,
            body,
            paths,
            span,
            ci,
            records,
            draft,
            labels,
            into,
            default_branch,
            onto,
            number,
            state,
        } = *self;
        [
            ("head", head == other.head),
            ("author", author == other.author),
            ("title", title == other.title),
            ("body", body == other.body),
            ("paths", paths == other.paths),
            ("span", span == other.span),
            ("ci", ci == other.ci),
            ("records", records == other.records),
            ("draft", draft == other.draft),
            ("labels", labels == other.labels),
            ("into", into == other.into),
            ("default_branch", default_branch == other.default_branch),
            ("onto", onto == other.onto),
            ("number", number == other.number),
            ("state", state == other.state),
        ]
        .into_iter()
        .filter(|(_, same)| !same)
        .map(|(name, _)| name)
        .collect()
    }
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
    pub fn brief(&self) -> Brief<'_> {
        Brief {
            head: &self.head,
            author: &self.author,
            title: &self.title,
            body: &self.body,
            paths: &self.paths,
            span: self.span.as_ref(),
            ci: &self.ci,
            records: &self.records,
            draft: self.proposed.draft,
            labels: &self.proposed.labels,
            into: self.proposed.into.as_deref(),
            default_branch: self.proposed.default_branch.as_deref(),
            onto: self.proposed.onto.as_ref(),
            number: self.proposed.number,
            state: self.proposed.state,
        }
    }

    pub fn description(&self) -> String {
        format!("{}\n\n{}", self.title, self.body)
    }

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
            .filter(|record| record.sha == self.head)
            .find_map(|record| match (&record.kind, &record.scope.check) {
                (RecordKind::Checks { passed }, None) => Some(*passed),
                (RecordKind::Checks { passed: false }, Some(_)) => Some(false),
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
        let started = self
            .records
            .iter()
            .filter(|record| {
                record.sha == self.head && matches!(record.kind, RecordKind::VerifyStarted { .. })
            })
            .cloned()
            .collect();
        Evidence {
            head: self.head.clone(),
            checks,
            verdict,
            replaces,
            started,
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
            loosens: Vec::new(),
            records,
            rejected,
            lines: None,
        }
    }
}
