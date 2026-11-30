use crate::check::config;
use crate::forge::Forge;
use crate::oracle;
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use std::path::Path;

const REMEMBERS_FROM: (u32, u32) = (2, 34);
const WRITES: [&str; 3] = ["WRITE", "MAINTAIN", "ADMIN"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Fine,
    Worth,
    Problem,
}

struct Report {
    lines: String,
    problems: usize,
}

impl Report {
    fn say(&mut self, found: Found, text: &str) {
        let word = match found {
            Found::Fine => "ok     ",
            Found::Worth => "warn   ",
            Found::Problem => {
                self.problems += 1;
                "problem"
            }
        };
        self.lines.push_str(&format!("{word}  {text}\n"));
    }
}

pub fn run() -> (String, bool) {
    let local = Local::new(Path::new("."));
    let mut report = Report {
        lines: String::new(),
        problems: 0,
    };
    match local.git_version() {
        Ok(version) if version >= REMEMBERS_FROM => {
            report.say(Found::Fine, &format!("git {}.{}", version.0, version.1));
        }
        Ok(version) => report.say(
            Found::Worth,
            &format!(
                "git {}.{} remembers no passes, so every check runs every time; passes are remembered from git {}.{}",
                version.0, version.1, REMEMBERS_FROM.0, REMEMBERS_FROM.1
            ),
        ),
        Err(error) => report.say(Found::Problem, &format!("git does not answer: {error}")),
    }
    if local.knows_the_default_branch() {
        report.say(
            Found::Fine,
            "refs/remotes/origin/HEAD names the default branch",
        );
    } else {
        report.say(
            Found::Worth,
            "refs/remotes/origin/HEAD is not set, so `mergelint check` cannot tell what the work touches and runs every check; run `git remote set-head origin --auto`",
        );
    }
    match config() {
        Ok(config) => configured(&mut report, &local, &config),
        Err(error) => report.say(
            Found::Problem,
            &format!("{error}; `mergelint init` writes a first one"),
        ),
    }
    let last = match report.problems {
        0 => "nothing to fix\n".to_owned(),
        1 => "1 problem to fix\n".to_owned(),
        many => format!("{many} problems to fix\n"),
    };
    report.lines.push_str(&last);
    (report.lines, report.problems == 0)
}

fn configured(report: &mut Report, local: &Local, config: &Config) {
    let rules = crate::check::rules(config);
    match &rules {
        Ok(ruleset) => report.say(
            Found::Fine,
            &format!(
                "mergelint.toml: {} on, {}",
                counted(ruleset.rules().count(), "rule"),
                counted(config.checks.len(), "check")
            ),
        ),
        Err(error) => report.say(Found::Problem, error),
    }
    for check in &config.checks {
        let program = first_word(&check.run);
        if !local.finds(program) {
            report.say(
                Found::Problem,
                &format!(
                    "[checks.{}] runs `{program}`, which is not found here",
                    check.name
                ),
            );
        }
    }
    for rule in &config.declared {
        if let mergelint_model::Demand::Command { run, .. } = &rule.demand {
            let program = first_word(run);
            if !local.finds(program) {
                report.say(
                    Found::Problem,
                    &format!("{} runs `{program}`, which is not found here", rule.id),
                );
            }
        }
    }
    if let Err(error) = oracle::of(config) {
        report.say(Found::Problem, &error);
    }
    match Forge::of(config) {
        Ok(Forge::Github(github)) => {
            let how = if github.through_the_cli() {
                "through the GitHub CLI"
            } else {
                "with the token in GITHUB_TOKEN or GH_TOKEN"
            };
            let Some(repository) = github.repository() else {
                report.say(
                    Found::Problem,
                    &format!(
                        "GitHub is reached {how}, but mergelint cannot tell which repository this is; set GITHUB_REPOSITORY to owner/name or add an origin remote"
                    ),
                );
                return;
            };
            report.say(
                Found::Fine,
                &format!("GitHub is reached {how}, for {repository}"),
            );
            let forge = Forge::Github(github);
            read_rules(report, &forge);
            if let Forge::Github(github) = &forge {
                match github.permission() {
                    Ok(permission) if WRITES.contains(&permission.as_str()) => report.say(
                        Found::Fine,
                        &format!("you may write to {repository}, so records and landings are yours to make"),
                    ),
                    Ok(permission) => report.say(
                        Found::Problem,
                        &format!(
                            "you may only {} {repository}; records written from here do not count, and nothing lands",
                            permission.to_lowercase()
                        ),
                    ),
                    Err(error) => report.say(
                        Found::Problem,
                        &format!("what you may do in {repository} could not be read: {error}"),
                    ),
                }
            }
        }
        Ok(forge) => {
            report.say(Found::Fine, "the forge is the command [forge] names");
            read_rules(report, &forge);
        }
        Err(error) => report.say(Found::Problem, &error),
    }
}

fn read_rules(report: &mut Report, forge: &Forge) {
    match forge.rules().rules() {
        Ok(Some(text)) => match mergelint_config::parse(&text) {
            Ok(_) => report.say(
                Found::Fine,
                "the default branch's mergelint.toml is read, and judges every change",
            ),
            Err(error) => report.say(
                Found::Problem,
                &format!("mergelint.toml on the default branch: {error}"),
            ),
        },
        Ok(None) => report.say(
            Found::Worth,
            "the default branch has no mergelint.toml yet, so the one here judges changes until it lands",
        ),
        Err(error) => report.say(Found::Problem, &error.to_string()),
    }
}

fn first_word(command: &str) -> &str {
    command.split_whitespace().next().unwrap_or_default()
}

fn counted(number: usize, what: &str) -> String {
    match number {
        1 => format!("1 {what}"),
        _ => format!("{number} {what}s"),
    }
}
