use crate::forge::Forge;
use crate::plugins;
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_engine::Ruleset;
use mergelint_runtime::{Bench, Checked, Failed, Machine, Tried, check, rehearse, resolve};
use std::fs;
use std::path::Path;

const FILE: &str = "mergelint.toml";

pub fn config() -> Result<Config, String> {
    let text = fs::read_to_string(FILE)
        .map_err(|error| format!("{FILE} could not be read in this directory: {error}"))?;
    mergelint_config::parse(&text).map_err(|error| format!("{FILE}: {error}"))
}

pub fn machine(local: &Local) -> Machine<'_> {
    Machine {
        checkout: local,
        runner: local,
        cache: local,
    }
}

pub fn rules(config: &Config) -> Result<Ruleset, String> {
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    resolve(&registry, config).map_err(|error| format!("{FILE}: {error}"))
}

pub fn try_out(fresh: bool) -> Result<Tried, String> {
    let local = Local::new(Path::new("."));
    rehearse(machine(&local), &config()?, fresh).map_err(|error| error.to_string())
}

pub fn record(reference: &str, fresh: bool, author: Option<&str>) -> Result<Checked, String> {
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
    check(bench, reference, &config, fresh, author).map_err(|error| error.to_string())
}

fn shown(tried: &Tried) -> String {
    let mut text = String::new();
    for check in &tried.failed {
        text.push_str(&format!("---- {}: {}\n", check.name, check.run));
        text.push_str(&check.output);
        if !check.output.ends_with('\n') {
            text.push('\n');
        }
    }
    if !tried.passed.is_empty() {
        text.push_str(&format!("ran and passed: {}\n", tried.passed.join(", ")));
    }
    if !tried.reused.is_empty() {
        text.push_str(&format!(
            "not run again, passed earlier on exactly these files: {} (--fresh runs them)\n",
            tried.reused.join(", ")
        ));
    }
    text
}

fn names(failed: &[Failed]) -> String {
    let names: Vec<&str> = failed.iter().map(|check| check.name.as_str()).collect();
    names.join(", ")
}

pub fn render_tried(tried: &Tried) -> String {
    let last = if tried.failed.is_empty() {
        "checks passed; nothing was recorded\n".to_owned()
    } else {
        format!(
            "checks failed: {}; nothing was recorded\n",
            names(&tried.failed)
        )
    };
    shown(tried) + &last
}

pub fn render_recorded(checked: &Checked) -> String {
    let last = if checked.tried.failed.is_empty() {
        format!("checks passed at {}; recorded\n", checked.head)
    } else {
        format!(
            "checks failed at {}: {}; recorded\n",
            checked.head,
            names(&checked.tried.failed)
        )
    };
    shown(&checked.tried) + &now(checked.standing.as_deref()) + &last
}

pub fn now(standing: Option<&str>) -> String {
    standing
        .map(|standing| format!("now: {standing}\n"))
        .unwrap_or_default()
}
