use crate::Askers;
use crate::card;
use mergelint_config::{Config, LandMessage};
use mergelint_engine::{Report, Ruleset, evaluate};
use mergelint_model::{Answers, Change, Message, Record, RecordKind, Role, Scope, Severity, Sha};
use mergelint_ports::{ChangeSource, Lander, Merging, MessageCommand, RecordWriter, Title};

use crate::check::*;

#[derive(Debug, Clone, Copy)]
pub struct Dock<'a> {
    pub changes: &'a dyn ChangeSource,
    pub records: &'a dyn RecordWriter,
    pub lander: &'a dyn Lander,
    pub askers: Askers<'a>,
    pub rules: &'a Ruleset,
}

#[derive(Debug, Clone, Copy)]
pub enum Wording<'a> {
    Given(&'a Message),
    Command {
        run: &'a str,
        by: &'a dyn MessageCommand,
    },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Order<'a> {
    pub by: Option<&'a str>,
    pub message: Option<Wording<'a>>,
    pub head: Option<&'a Sha>,
    pub onto: Option<&'a Sha>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readying {
    NotDraft,
    Refused(Report),
    Marked(Sha),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Landing {
    Refused(Report),
    Landed {
        head: Sha,
        landed_as: Sha,
        receipt: Result<(), String>,
        warned: Report,
    },
}

pub fn ready(dock: Dock<'_>, reference: &str) -> Result<Readying, CheckError> {
    dock.lander.admits(reference).map_err(CheckError::Source)?;
    let change = crate::proposed(dock.changes, reference).map_err(CheckError::Source)?;
    if !change.proposed.draft {
        return Ok(Readying::NotDraft);
    }
    let change = crate::collected(dock.askers, dock.changes, reference, dock.rules, &change);
    let answers = crate::asked(dock.askers, dock.rules, &change, crate::Stage::Judging);
    let report = evaluate(&change, dock.rules, &answers);
    let owed = report.findings.iter().any(|finding| {
        finding.severity == Severity::Error && !finding.last && finding.owed_by != Role::Nobody
    });
    if owed {
        return Ok(Readying::Refused(report));
    }
    dock.lander
        .ready(reference, &change.head)
        .map_err(CheckError::Source)?;
    Ok(Readying::Marked(change.head))
}

fn trailers(change: &Change, config: &Config) -> Vec<String> {
    let evidence = change.evidence(config.carries);
    evidence
        .checks
        .iter()
        .chain(&evidence.verdict)
        .map(|record| {
            let by = record.by.to_string();
            format!(
                "Mergelint-Record: {}",
                Record::compose(
                    &config.prefix,
                    &record.kind,
                    &record.sha,
                    Some(&by),
                    &record.scope
                )
            )
        })
        .collect()
}

fn worded(
    writer: &dyn MessageCommand,
    run: &str,
    change: &Change,
    config: &Config,
) -> Result<Message, CheckError> {
    let text = writer
        .message(run, &change.brief(), &trailers(change, config))
        .map_err(CheckError::MessageCommand)?;
    Message::parse(&text).map_err(|reason| {
        CheckError::MessageCommand(format!(
            "it printed a message that cannot be landed with: {reason}"
        ))
    })
}

fn landing_message<'a>(
    change: &'a Change,
    config: &Config,
    given: Option<&'a Message>,
) -> (Option<Title<'a>>, Option<String>) {
    let trailers = trailers(change, config).join("\n");
    let joined = |text: &str| match (
        text.trim_start_matches(['\r', '\n']).trim_end(),
        trailers.is_empty(),
    ) {
        ("", true) => None,
        ("", false) => Some(trailers.clone()),
        (text, true) => Some(text.to_owned()),
        (text, false) if ends_in_trailers(text) => Some(format!("{text}\n{trailers}")),
        (text, false) => Some(format!("{text}\n\n{trailers}")),
    };
    if rebases(config) {
        return (None, None);
    }
    if let Some(given) = given {
        return (Some(Title::Given(&given.title)), joined(&given.body));
    }
    match config.land_message {
        LandMessage::ForgeDefault => (None, None),
        LandMessage::Records => (None, joined("")),
        LandMessage::PullRequest => (Some(Title::Change(&change.title)), joined(&change.body)),
    }
}

const RERUNS_AT_MOST: usize = 1;

fn judged_again(
    dock: Dock<'_>,
    reference: &str,
    mut judged: Change,
    onto: &Sha,
    mut answers: Answers,
) -> Result<(Change, Report), CheckError> {
    let mut reruns = 0;
    loop {
        let again = read_again(dock, reference, &judged, onto)?;
        answers = crate::reasked(dock.askers, dock.rules, &judged, &again, answers);
        let report = judged_for_landing(dock, reference, &again, &answers)?;
        let changed = judged.brief().differs(&again.brief());
        if report.blocked() || changed.is_empty() {
            return Ok((again, report));
        }
        if reruns == RERUNS_AT_MOST {
            return Err(CheckError::ChangedWhileJudged { changed });
        }
        reruns += 1;
        crate::commanded(
            dock.askers,
            dock.rules,
            &again,
            crate::Stage::Landing,
            &mut answers,
        );
        let report = judged_for_landing(dock, reference, &again, &answers)?;
        if report.blocked() {
            return Ok((again, report));
        }
        judged = again;
    }
}

fn read_again(
    dock: Dock<'_>,
    reference: &str,
    judged: &Change,
    onto: &Sha,
) -> Result<Change, CheckError> {
    let again = crate::proposed(dock.changes, reference).map_err(CheckError::Source)?;
    if again.head != judged.head {
        return Err(CheckError::MovedWhileJudged {
            judged: judged.head.clone(),
            head: again.head,
        });
    }
    match &again.proposed.onto {
        Some(is) if is == onto => {}
        Some(is) => {
            return Err(CheckError::BranchMovedWhileJudged {
                branch: landing_on(&again),
                was: onto.clone(),
                is: is.clone(),
            });
        }
        None => {
            return Err(CheckError::BranchUnknownWhileJudged {
                branch: landing_on(&again),
            });
        }
    }
    Ok(crate::collected(
        dock.askers,
        dock.changes,
        reference,
        dock.rules,
        &again,
    ))
}

pub(crate) fn onto_while_commanded(
    rules: &Ruleset,
    change: &Change,
) -> Result<Option<Sha>, CheckError> {
    if rules.commands(change).is_empty() {
        return Ok(None);
    }
    change
        .proposed
        .onto
        .clone()
        .map(Some)
        .ok_or_else(|| CheckError::BranchUnknown {
            branch: landing_on(change),
        })
}

fn landing_on(change: &Change) -> String {
    change
        .proposed
        .into
        .clone()
        .or_else(|| change.proposed.default_branch.clone())
        .unwrap_or_else(|| "the branch it lands on".to_owned())
}

fn judged_for_landing(
    dock: Dock<'_>,
    reference: &str,
    change: &Change,
    answers: &Answers,
) -> Result<Report, CheckError> {
    crate::evaluated(dock.changes, reference, dock.rules, change, answers)
        .map(|(report, _)| report)
        .map_err(CheckError::Source)
}

fn rebases(config: &Config) -> bool {
    config.land_method.as_deref() == Some("rebase")
}

fn ends_in_trailers(text: &str) -> bool {
    let last = text.rsplit("\n\n").next().unwrap_or_default();
    let is_trailer = |line: &str| {
        line.split_once(": ").is_some_and(|(token, value)| {
            !token.is_empty()
                && !value.trim().is_empty()
                && token
                    .chars()
                    .all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
        })
    };
    let mut lines = last.lines();
    lines.next().is_some_and(is_trailer)
        && lines.all(|line| line.starts_with([' ', '\t']) || is_trailer(line))
}

pub fn land(
    dock: Dock<'_>,
    reference: &str,
    config: &Config,
    order: Order<'_>,
) -> Result<Landing, CheckError> {
    let by = named(order.by)?;
    if order.message.is_some() && rebases(config) {
        return Err(CheckError::MessageWithRebase);
    }
    dock.lander.admits(reference).map_err(CheckError::Source)?;
    if order.message.is_some() {
        dock.lander
            .takes_message(reference)
            .map_err(CheckError::Source)?;
    }
    let change = crate::proposed(dock.changes, reference).map_err(CheckError::Source)?;
    if let Some(judged) = order.head
        && change.head != *judged
    {
        return Err(CheckError::NotTheHeadJudged {
            head: change.head,
            judged: judged.clone(),
        });
    }
    if let Some(named) = order.onto {
        match &change.proposed.onto {
            Some(at) if at == named => {}
            Some(at) => {
                return Err(CheckError::NotTheBranchJudged {
                    branch: landing_on(&change),
                    at: at.clone(),
                    named: named.clone(),
                });
            }
            None => {
                return Err(CheckError::BranchUnknownToCompare {
                    branch: landing_on(&change),
                });
            }
        }
    }
    let change = crate::collected(dock.askers, dock.changes, reference, dock.rules, &change);
    let commanded = onto_while_commanded(dock.rules, &change)?;
    let answers = crate::asked(dock.askers, dock.rules, &change, crate::Stage::Landing);
    let report = judged_for_landing(dock, reference, &change, &answers)?;
    if report.blocked() {
        return Ok(Landing::Refused(report));
    }
    let (change, report) = match &commanded {
        Some(onto) => judged_again(dock, reference, change, onto, answers)?,
        None => (change, report),
    };
    if report.blocked() {
        return Ok(Landing::Refused(report));
    }
    let worded = match order.message {
        Some(Wording::Command { run, by: writer }) => Some(worded(writer, run, &change, config)?),
        Some(Wording::Given(given)) => Some(given.clone()),
        None => None,
    };
    let (title, message) = landing_message(&change, config, worded.as_ref());
    let merging = Merging {
        method: config.land_method.as_deref(),
        title,
        message: message.as_deref(),
    };
    let head = change.head.clone();
    let landed_as = dock
        .lander
        .land(reference, &head, &merging)
        .map_err(CheckError::Source)?;
    let line = Record::compose(
        &config.prefix,
        &RecordKind::Landed {
            landed_as: landed_as.clone(),
        },
        &head,
        by,
        &Scope::default(),
    );
    let warnings = report.findings.len();
    let receipt = dock
        .records
        .write(
            reference,
            &card::landed(line, &head, &landed_as, by, warnings).text(None),
        )
        .map(|_| ())
        .map_err(|error| error.to_string());
    Ok(Landing::Landed {
        head,
        landed_as,
        receipt,
        warned: report,
    })
}
