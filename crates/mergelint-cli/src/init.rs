use crate::plugins;
use mergelint_config::{PLACEHOLDER, parse, starter};
use mergelint_model::is_name;
use std::fs;
use std::path::Path;

const FILE: &str = "mergelint.toml";

type Pairs = Vec<(String, String)>;

pub fn asked(words: &[&str]) -> Option<(Vec<String>, Pairs)> {
    let mut extends = Vec::new();
    let mut checks = Vec::new();
    for pair in words.chunks(2) {
        match pair {
            ["--extends", preset] => extends.push((*preset).to_owned()),
            ["--check", check] => {
                let (name, run) = check.split_once('=')?;
                checks.push((name.to_owned(), run.to_owned()));
            }
            _ => return None,
        }
    }
    Some((extends, checks))
}

pub fn run(extends: &[String], checks: &[(String, String)]) -> Result<String, String> {
    if Path::new(FILE).exists() {
        return Err(format!("{FILE} is already here; edit it instead"));
    }
    let extends = if extends.is_empty() {
        vec!["mergelint/recommended".to_owned()]
    } else {
        extends.to_vec()
    };
    let placeholder = checks.is_empty();
    let checks = if placeholder {
        vec![("test".to_owned(), PLACEHOLDER.to_owned())]
    } else {
        checks.to_vec()
    };
    if let Some((name, _)) = checks
        .iter()
        .find(|(name, run)| !is_name(name) || run.trim().is_empty())
    {
        return Err(format!(
            "--check takes <name>=<command>, with a name of lowercase words joined by hyphens, not \"{name}\""
        ));
    }
    let text = starter(&extends, &checks);
    let config = parse(&text).map_err(|error| error.to_string())?;
    plugins::registry()
        .and_then(|registry| registry.ruleset(&config.extends, &config.levels))
        .map_err(|error| error.to_string())?;
    fs::write(FILE, &text).map_err(|error| format!("{FILE} could not be written: {error}"))?;
    let names: Vec<&str> = checks.iter().map(|(name, _)| name.as_str()).collect();
    let mut told = format!(
        "wrote {FILE}: extends {}; checks: {}\n",
        extends.join(", "),
        names.join(", ")
    );
    if placeholder {
        told.push_str(
            "the check is a placeholder that fails; put the command that runs your tests in its place\n",
        );
    }
    Ok(told)
}
