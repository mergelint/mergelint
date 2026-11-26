use crate::plugins;
use mergelint_adapter_github::Github;
use mergelint_engine::Report;
use mergelint_model::Severity;
use mergelint_runtime::{Outside, judge as judge_change};
use std::fs;

const FILE: &str = "mergelint.toml";

pub fn judge(reference: &str) -> Result<Report, String> {
    let text = fs::read_to_string(FILE)
        .map_err(|error| format!("{FILE} could not be read in this directory: {error}"))?;
    let config = mergelint_config::parse(&text).map_err(|error| format!("{FILE}: {error}"))?;
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let github = Github::new("gh", &config.prefix, &config.writers);
    let outside = Outside {
        changes: &github,
        oracle: None,
    };
    judge_change(outside, reference, &registry, &config).map_err(|error| match error {
        mergelint_runtime::JudgeError::Rules(error) => format!("{FILE}: {error}"),
        mergelint_runtime::JudgeError::Source(error) => error.to_string(),
    })
}

pub fn render(report: &Report) -> String {
    let mut text = String::new();
    for finding in &report.findings {
        let level = match finding.severity {
            Severity::Error => "error",
            Severity::Warn | Severity::Off => "warn ",
        };
        text.push_str(&format!("{level}  {}  {}\n", finding.rule, finding.message));
    }
    text.push_str(if report.blocked() {
        "cannot merge\n"
    } else {
        "can merge\n"
    });
    text
}
