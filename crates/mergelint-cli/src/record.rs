use crate::check::{config, machine, now, rules};
use crate::forge::Forge;
use crate::oracle;
use mergelint_adapter_local::Local;
use mergelint_model::Verdict;
use mergelint_runtime::{Bench, submit as submit_change, verdict as record_verdict};
use std::path::Path;

pub fn verdict(
    reference: &str,
    token: &str,
    by: Option<&str>,
    notes: Option<&str>,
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
    let config = config()?;
    let forge = Forge::of(&config)?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config);
    let jev = oracle::of(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: rules.as_ref().ok(),
        oracle: oracle::port(&jev),
    };
    let recorded = record_verdict(bench, reference, verdict, by, notes.as_deref(), &config)
        .map_err(|error| error.to_string())?;
    let by = by.map(|name| format!(" by {name}")).unwrap_or_default();
    Ok(format!(
        "{}recorded {token} at {}{by}\n",
        now(&recorded.standing),
        recorded.head
    ))
}

pub fn submit(reference: &str, by: &str) -> Result<String, String> {
    let config = config()?;
    let forge = Forge::of(&config)?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config);
    let jev = oracle::of(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: rules.as_ref().ok(),
        oracle: oracle::port(&jev),
    };
    let recorded =
        submit_change(bench, reference, by, &config).map_err(|error| error.to_string())?;
    Ok(format!(
        "{}recorded {by} as the author at {}\n",
        now(&recorded.standing),
        recorded.head
    ))
}
