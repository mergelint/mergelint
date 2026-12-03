use crate::check::{config, machine, now, process, rules, settled_with_rules};
use crate::forge::Forge;
use crate::oracle;
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_model::{Message, Sha, Verdict};
use mergelint_runtime::{
    Askers, Bench, CheckError, Dock, Hold, How, Landing, Order, Readying, Started, Wording,
    land as land_change, ready as ready_change, submit as submit_change, verdict as record_verdict,
    verify_start,
};
use std::path::Path;

pub fn verdict(
    reference: &str,
    token: &str,
    by: Option<&str>,
    notes: Option<&str>,
    whole: bool,
    head: Option<&Sha>,
) -> Result<String, String> {
    let verdict = Verdict::parse(token).ok_or_else(|| {
        format!("{token} is not a verdict; use PASS, PASS+NOTES, FAIL, cannot-run or not-run")
    })?;
    let notes = match notes {
        Some(file) => Some(
            std::fs::read_to_string(file)
                .map_err(|error| format!("the notes in {file} could not be read: {error}"))?,
        ),
        None => None,
    };
    let (config, forge, ruled) = settled_with_rules()?;
    let registry = crate::plugins::registry().map_err(|error| error.to_string())?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config);
    let jev = oracle::of(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: rules.as_ref().ok(),
        askers: Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: process(&registry, &ruled, &forge),
        },
    };
    let how = How {
        notes: notes.as_deref(),
        whole,
        head,
    };
    let recorded = record_verdict(bench, reference, verdict, by, how, &config)
        .map_err(|error| error.to_string())?;
    let by = by.map(|name| format!(" by {name}")).unwrap_or_default();
    let about = match (&recorded.after, config.builds_on_verdicts) {
        (Some(after), _) => format!(", about what changed since {after}"),
        (None, true) => ", about the whole change".to_owned(),
        (None, false) => String::new(),
    };
    Ok(format!(
        "{}recorded {token} at {}{by}{about}\n",
        now(&recorded.standing),
        recorded.head
    ))
}

pub fn submit(reference: &str, by: &str) -> Result<String, String> {
    let (config, forge, ruled) = settled_with_rules()?;
    let registry = crate::plugins::registry().map_err(|error| error.to_string())?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config);
    let jev = oracle::of(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: rules.as_ref().ok(),
        askers: Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: process(&registry, &ruled, &forge),
        },
    };
    let recorded =
        submit_change(bench, reference, by, &config).map_err(|error| error.to_string())?;
    Ok(format!(
        "{}recorded {by} as the author at {}\n",
        now(&recorded.standing),
        recorded.head
    ))
}

pub fn start(reference: &str, by: &str, take_over: bool) -> Result<Started, String> {
    let (config, forge, ruled) = settled_with_rules()?;
    let registry = crate::plugins::registry().map_err(|error| error.to_string())?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config);
    let jev = oracle::of(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: rules.as_ref().ok(),
        askers: Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: process(&registry, &ruled, &forge),
        },
    };
    verify_start(bench, reference, by, take_over, &config).map_err(|error| error.to_string())
}

pub fn render_started(started: &Started, reference: &str, by: &str) -> Result<String, String> {
    let depth = |depth: Option<&str>, ask: Option<&String>| match (depth, ask) {
        (Some(depth), Some(ask)) => format!("depth: {depth} ({ask})\n"),
        (Some(depth), None) => format!("depth: {depth}\n"),
        (None, _) => String::new(),
    };
    let wanted = &started.wanted;
    let asked = match &wanted.since {
        Some(since) => format!(
            "since: {}, where a verdict is recorded; read it, then verify what changed since ({})\n{}",
            since.after,
            match since.commits {
                1 => "1 commit".to_owned(),
                more => format!("{more} commits"),
            },
            depth(since.depth.as_deref(), since.ask.as_ref())
        ),
        None if !wanted.needs_verdict() => format!(
            "depth: {}; no verdict is asked for this change\n",
            wanted.depth.as_deref().unwrap_or_default()
        ),
        None => depth(wanted.depth.as_deref(), wanted.ask.as_ref()),
    };
    let now = match (&started.hold, &started.standing) {
        (Hold::Yours, Some(standing)) => now(standing),
        _ => String::new(),
    };
    match &started.hold {
        Hold::Yours => Ok(format!(
            "{now}{asked}started: {by} is verifying {head}; record the verdict with `mergelint verdict {reference} <verdict> --by {by} --head {head}`\n",
            head = started.head
        )),
        Hold::Theirs(holder) => Ok(format!(
            "wait: {}\n",
            crate::can_merge::held(&holder.to_string(), reference)
        )),
        Hold::NothingOwed => Ok(format!(
            "done: can merge; there is nothing to verify at {}\n",
            started.head
        )),
        Hold::Void(why) => Err(format!("the start is written and does not hold: {why}")),
        Hold::Unconfirmed(why) => Err(format!(
            "the start is written, but whether it holds could not be read back: {why}; ask `mergelint next {reference} --as verifier --by {by}`"
        )),
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MessageFrom<'a> {
    File(&'a str),
    Command(&'a str),
}

pub fn land(
    reference: &str,
    by: Option<&str>,
    message: Option<MessageFrom<'_>>,
    head: Option<&Sha>,
    onto: Option<&Sha>,
) -> Result<Landing, String> {
    let given = match message {
        Some(MessageFrom::File(file)) => Some(
            std::fs::read_to_string(file)
                .map_err(|error| format!("the message in {file} could not be read: {error}"))
                .and_then(|text| {
                    Message::parse(&text).map_err(|reason| {
                        format!("the message in {file} cannot be landed with: {reason}")
                    })
                })?,
        ),
        Some(MessageFrom::Command(_)) | None => None,
    };
    let local = Local::new(Path::new("."));
    let message = match message {
        Some(MessageFrom::Command(run)) => Some(Wording::Command { run, by: &local }),
        Some(MessageFrom::File(_)) => given.as_ref().map(Wording::Given),
        None => None,
    };
    judged_here(reference, |dock, reference, config| {
        land_change(
            dock,
            reference,
            config,
            Order {
                by,
                message,
                head,
                onto,
            },
        )
    })
}

pub fn ready(reference: &str) -> Result<Readying, String> {
    judged_here(reference, |dock, reference, _| {
        ready_change(dock, reference)
    })
}

fn judged_here<T>(
    reference: &str,
    act: impl FnOnce(Dock<'_>, &str, &Config) -> Result<T, CheckError>,
) -> Result<T, String> {
    let reference = &crate::forge::resolved(reference)?;
    Forge::of(&crate::check::reached(&config()?)?)?
        .lander()
        .admits(reference)
        .map_err(|error| error.to_string())?;
    let (config, forge, ruled) = settled_with_rules()?;
    let registry = crate::plugins::registry().map_err(|error| error.to_string())?;
    let rules = rules(&config)?;
    let jev = oracle::of(&config)?;
    let local = Local::new(Path::new("."));
    let dock = Dock {
        changes: forge.changes(),
        records: forge.records(),
        lander: forge.lander(),
        askers: Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: process(&registry, &ruled, &forge),
        },
        rules: &rules,
    };
    act(dock, reference, &config).map_err(|error| error.to_string())
}
