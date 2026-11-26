use crate::check::{config, machine, now, rules};
use crate::forge::Forge;
use mergelint_adapter_local::Local;
use mergelint_model::Verdict;
use mergelint_runtime::{Bench, submit as submit_change, verdict as record_verdict};
use std::path::Path;

pub fn verdict(reference: &str, token: &str, by: Option<&str>) -> Result<String, String> {
    let verdict = Verdict::parse(token).ok_or_else(|| {
        format!("{token} is not a verdict; use PASS, PASS+NOTES, FAIL, cannot-run or not-run")
    })?;
    let config = config()?;
    let forge = Forge::of(&config)?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: &rules,
    };
    let recorded = record_verdict(bench, reference, verdict, by, &config)
        .map_err(|error| error.to_string())?;
    let by = by.map(|name| format!(" by {name}")).unwrap_or_default();
    Ok(format!(
        "{}recorded {token} at {}{by}\n",
        now(recorded.standing.as_deref()),
        recorded.head
    ))
}

pub fn submit(reference: &str, by: &str) -> Result<String, String> {
    let config = config()?;
    let forge = Forge::of(&config)?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: &rules,
    };
    let recorded =
        submit_change(bench, reference, by, &config).map_err(|error| error.to_string())?;
    Ok(format!(
        "{}recorded {by} as the author at {}\n",
        now(recorded.standing.as_deref()),
        recorded.head
    ))
}
