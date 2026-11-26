use mergelint_adapter_github::Github;
use mergelint_adapter_local::Local;
use mergelint_runtime::{Bench, Checked, check};
use std::fs;
use std::path::Path;

const FILE: &str = "mergelint.toml";

pub fn run(reference: &str) -> Result<Checked, String> {
    let text = fs::read_to_string(FILE)
        .map_err(|error| format!("{FILE} could not be read in this directory: {error}"))?;
    let config = mergelint_config::parse(&text).map_err(|error| format!("{FILE}: {error}"))?;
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

pub fn render(checked: &Checked) -> String {
    let mut text = String::new();
    for failed in &checked.failed {
        text.push_str(&format!("---- {}: {}\n", failed.name, failed.run));
        text.push_str(&failed.output);
        if !failed.output.ends_with('\n') {
            text.push('\n');
        }
    }
    if checked.failed.is_empty() {
        text.push_str(&format!("checks passed at {}\n", checked.head));
    } else {
        let names: Vec<&str> = checked
            .failed
            .iter()
            .map(|failed| failed.name.as_str())
            .collect();
        text.push_str(&format!(
            "checks failed at {}: {}\n",
            checked.head,
            names.join(", ")
        ));
    }
    text
}
