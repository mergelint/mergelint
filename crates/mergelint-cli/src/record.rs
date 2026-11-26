use crate::check::{config, machine};
use mergelint_adapter_github::Github;
use mergelint_adapter_local::Local;
use mergelint_model::Verdict;
use mergelint_runtime::{Bench, submit as submit_change, verdict as record_verdict};
use std::path::Path;

pub fn verdict(reference: &str, token: &str, by: Option<&str>) -> Result<String, String> {
    let verdict = Verdict::parse(token).ok_or_else(|| {
        format!("{token} is not a verdict; use PASS, PASS+NOTES, FAIL, cannot-run or not-run")
    })?;
    let config = config()?;
    let github = Github::new("gh", &config.prefix, &config.writers);
    let local = Local::new(Path::new("."));
    let bench = Bench {
        changes: &github,
        records: &github,
        machine: machine(&local),
    };
    let head = record_verdict(bench, reference, verdict, by, &config)
        .map_err(|error| error.to_string())?;
    let by = by.map(|name| format!(" by {name}")).unwrap_or_default();
    Ok(format!("recorded {token} at {head}{by}\n"))
}

pub fn submit(reference: &str, by: &str) -> Result<String, String> {
    let config = config()?;
    let github = Github::new("gh", &config.prefix, &config.writers);
    let head = submit_change(&github, &github, reference, by, &config)
        .map_err(|error| error.to_string())?;
    Ok(format!("recorded {by} as the author at {head}\n"))
}
