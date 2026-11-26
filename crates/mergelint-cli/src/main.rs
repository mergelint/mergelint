mod can_merge;
mod plugins;

use mergelint_engine::Judgment;
use std::io::{self, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage: mergelint <command>

Commands:
  can-merge <pull request>  Judge a pull request by the rules in mergelint.toml
  rules                     List the rules and presets the installed plugins define
  --version                 Print the version
";

const NO: u8 = 1;
const USAGE_ERROR: u8 = 2;
const COULD_NOT_RUN: u8 = 3;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--version"] => say(&format!("mergelint {}\n", env!("CARGO_PKG_VERSION"))),
        ["rules"] => match rules() {
            Ok(text) => say(&text),
            Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
        },
        ["can-merge", reference] if !reference.starts_with('-') => {
            match can_merge::judge(reference) {
                Ok(report) if report.blocked() => {
                    say(&can_merge::render(&report));
                    ExitCode::from(NO)
                }
                Ok(report) => say(&can_merge::render(&report)),
                Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
            }
        }
        _ => fail(USAGE, USAGE_ERROR),
    }
}

fn rules() -> Result<String, String> {
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let mut text = String::new();
    for rule in registry.rules() {
        let asks = match rule.judgment {
            Judgment::Answer(_) => " (asks an oracle)",
            Judgment::Facts(_) => "",
        };
        text.push_str(&format!("{}  {}{asks}\n", rule.id, rule.summary));
    }
    for preset in registry.presets() {
        text.push_str(&format!("preset {preset}\n"));
    }
    Ok(text)
}

fn say(text: &str) -> ExitCode {
    match io::stdout().lock().write_all(text.as_bytes()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(COULD_NOT_RUN),
    }
}

fn fail(text: &str, code: u8) -> ExitCode {
    let _ = io::stderr().lock().write_all(text.as_bytes());
    ExitCode::from(code)
}
