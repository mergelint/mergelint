use crate::check::settled;
use crate::oracle;
use crate::plugins;
use mergelint_adapter_local::Local;
use mergelint_model::{Severity, Sha};
use mergelint_runtime::{Askers, Audit, audit};
use std::collections::BTreeMap;
use std::path::Path;

pub fn run(limit: usize) -> Result<String, String> {
    let (config, forge) = settled()?;
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let jev = oracle::of(&config)?;
    let local = Local::new(Path::new("."));
    let audited = audit(
        forge.history(),
        forge.changes(),
        Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: None,
        },
        limit,
        &registry,
        &config,
    )
    .map_err(|error| error.to_string())?;
    Ok(render(&audited))
}

pub fn render(audit: &Audit) -> String {
    let audited = &audit.audited;
    let mut text = String::new();
    let mut stopped = 0;
    let mut unjudged = 0;
    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();
    for one in audited {
        let verdict = match &one.outcome {
            Err(problem) => {
                unjudged += 1;
                format!("not judged: {problem}")
            }
            Ok(report) if report.blocked() => {
                stopped += 1;
                let mut rules: Vec<String> = report
                    .findings
                    .iter()
                    .filter(|finding| finding.severity == Severity::Error)
                    .map(|finding| finding.rule.to_string())
                    .collect();
                rules.dedup();
                for rule in &rules {
                    *by_rule.entry(rule.clone()).or_default() += 1;
                }
                format!("stopped by {}", rules.join(", "))
            }
            Ok(_) => "would pass".to_owned(),
        };
        let (reference, how) = match Sha::parse(&one.reference) {
            Ok(_) => {
                let commits = one
                    .commits
                    .filter(|commits| *commits > 1)
                    .map(|commits| format!(", {commits} commits"))
                    .unwrap_or_default();
                (
                    one.reference.get(..12).unwrap_or(&one.reference),
                    format!(" (no pull request{commits})"),
                )
            }
            Err(_) => (one.reference.as_str(), String::new()),
        };
        text.push_str(&format!("{reference}  {verdict}  {}{how}\n", one.title));
    }
    let passed = audited.len() - stopped - unjudged;
    text.push_str(&format!(
        "landed changes judged by today's rules: {}; {stopped} would be stopped, {passed} would pass, {unjudged} could not be judged\n",
        audited.len()
    ));
    let mut counts: Vec<(String, usize)> = by_rule.into_iter().collect();
    counts.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
    for (rule, count) in counts {
        text.push_str(&format!("{count:>4}  {rule}\n"));
    }
    if !audit.unjudged.is_empty() {
        let rules: Vec<String> = audit.unjudged.iter().map(ToString::to_string).collect();
        text.push_str(&format!(
            "not judged by audit, which cannot tell them for a change already landed: {}\n",
            rules.join(", ")
        ));
    }
    text
}
