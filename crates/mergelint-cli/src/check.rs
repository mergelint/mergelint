use mergelint_adapter_github::Github;
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_runtime::{Bench, Checked, Failed, check, rehearse};
use std::fs;
use std::path::Path;

const FILE: &str = "mergelint.toml";

fn config() -> Result<Config, String> {
    let text = fs::read_to_string(FILE)
        .map_err(|error| format!("{FILE} could not be read in this directory: {error}"))?;
    mergelint_config::parse(&text).map_err(|error| format!("{FILE}: {error}"))
}

pub fn try_out() -> Result<Vec<Failed>, String> {
    let local = Local::new(Path::new("."));
    rehearse(&local, &config()?).map_err(|error| error.to_string())
}

pub fn record(reference: &str) -> Result<Checked, String> {
    let config = config()?;
    let github = Github::new("gh", &config.prefix, &config.writers);
    let local = Local::new(Path::new("."));
    let bench = Bench {
        changes: &github,
        records: &github,
        checkout: &local,
        runner: &local,
    };
    check(bench, reference, &config).map_err(|error| error.to_string())
}

fn outputs(failed: &[Failed]) -> String {
    let mut text = String::new();
    for check in failed {
        text.push_str(&format!("---- {}: {}\n", check.name, check.run));
        text.push_str(&check.output);
        if !check.output.ends_with('\n') {
            text.push('\n');
        }
    }
    text
}

fn names(failed: &[Failed]) -> String {
    let names: Vec<&str> = failed.iter().map(|check| check.name.as_str()).collect();
    names.join(", ")
}

pub fn render_tried(failed: &[Failed]) -> String {
    let last = if failed.is_empty() {
        "checks passed; nothing was recorded\n".to_owned()
    } else {
        format!("checks failed: {}; nothing was recorded\n", names(failed))
    };
    outputs(failed) + &last
}

pub fn render_recorded(checked: &Checked) -> String {
    let last = if checked.failed.is_empty() {
        format!("checks passed at {}; recorded\n", checked.head)
    } else {
        format!(
            "checks failed at {}: {}; recorded\n",
            checked.head,
            names(&checked.failed)
        )
    };
    outputs(&checked.failed) + &last
}
