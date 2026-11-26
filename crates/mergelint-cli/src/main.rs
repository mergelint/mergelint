mod audit;
mod can_merge;
mod check;
mod forge;
mod init;
mod oracle;
mod plugins;
mod record;

use std::io::{self, Write};
use std::process::ExitCode;

const USAGE: &str = "Usage: mergelint <command>

A <change> is a pull request (its number, URL or branch) or a commit (its full
hash or URL, or HEAD for the commit checked out here).

Commands:
  init [--extends <preset>]... [--check <name>=<command>]...
                            Write a first mergelint.toml here
  check [--fresh]           Run the checks in mergelint.toml; record nothing.
                            A check that passed on these exact files is not run
                            again unless --fresh is given
  check <change> [--by <name>] [--fresh]
                            Run them on the change's head and record the result;
                            --by also records who the author is
  submit <change> --by <name>
                            Record who the author of the change is
  verdict <change> <verdict> [--by <name>]
                            Record a verdict at the change's head:
                            PASS, PASS+NOTES, FAIL, cannot-run or not-run
  can-merge <change>        Judge a change by the rules in mergelint.toml
  next <change> [--as author|verifier]
                            The one next thing to do for the change
  audit [--limit <n>]       Judge the last merged pull requests by today's rules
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
        ["init", rest @ ..] => match init::asked(rest) {
            Some((extends, checks)) => told(init::run(&extends, &checks)),
            None => fail(USAGE, USAGE_ERROR),
        },
        ["audit"] => told(audit::run(30)),
        ["audit", "--limit", limit] => match limit.parse::<usize>() {
            Ok(limit) if (1..=200).contains(&limit) => told(audit::run(limit)),
            _ => fail(USAGE, USAGE_ERROR),
        },
        ["next", reference] if !reference.starts_with('-') => told(
            can_merge::judge(reference)
                .map(|report| can_merge::render_next(&report, reference, None)),
        ),
        ["next", reference, "--as", role] if !reference.starts_with('-') => {
            match can_merge::role(role) {
                Some(role) => told(
                    can_merge::judge(reference)
                        .map(|report| can_merge::render_next(&report, reference, Some(role))),
                ),
                None => fail(USAGE, USAGE_ERROR),
            }
        }
        ["verdict", rest @ ..] => match named(rest) {
            Some((by, [reference, token])) if !reference.starts_with('-') => {
                told(record::verdict(reference, token, by))
            }
            _ => fail(USAGE, USAGE_ERROR),
        },
        ["submit", rest @ ..] => match named(rest) {
            Some((Some(by), [reference])) if !reference.starts_with('-') => {
                told(record::submit(reference, by))
            }
            _ => fail(USAGE, USAGE_ERROR),
        },
        ["check", rest @ ..] => {
            let fresh = rest.contains(&"--fresh");
            let others: Vec<&str> = rest
                .iter()
                .copied()
                .filter(|word| *word != "--fresh")
                .collect();
            match named(&others) {
                Some((None, [])) => match check::try_out(fresh) {
                    Ok(tried) => answer(&check::render_tried(&tried), tried.failed.is_empty()),
                    Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
                },
                Some((author, [reference])) if !reference.starts_with('-') => {
                    match check::record(reference, fresh, author) {
                        Ok(checked) => answer(
                            &check::render_recorded(&checked),
                            checked.tried.failed.is_empty(),
                        ),
                        Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
                    }
                }
                _ => fail(USAGE, USAGE_ERROR),
            }
        }
        _ => fail(USAGE, USAGE_ERROR),
    }
}

fn rules() -> Result<String, String> {
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let mut text = String::new();
    for rule in registry.rules() {
        let asks = if rule.asks() { " (asks an oracle)" } else { "" };
        text.push_str(&format!("{}  {}{asks}\n", rule.id, rule.summary));
    }
    for preset in registry.presets() {
        text.push_str(&format!("preset {preset}\n"));
    }
    Ok(text)
}

fn named<'a>(words: &'a [&'a str]) -> Option<(Option<&'a str>, &'a [&'a str])> {
    match words {
        [rest @ .., "--by", name] => Some((Some(name), rest)),
        rest if rest.contains(&"--by") => None,
        rest => Some((None, rest)),
    }
}

pub fn note(text: &str) {
    let _ = io::stderr().lock().write_all(text.as_bytes());
}

fn told(outcome: Result<String, String>) -> ExitCode {
    match outcome {
        Ok(text) => say(&text),
        Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
    }
}

fn answer(text: &str, yes: bool) -> ExitCode {
    let said = say(text);
    if yes { said } else { ExitCode::from(NO) }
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
