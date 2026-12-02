use crate::check::config;
use crate::forge::Forge;
use crate::oracle;
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_model::{Demand, RuleId, Severity};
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
        if let Some(program) = program(&check.run).filter(|program| !local.finds(program)) {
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
        if let Demand::Command { run, .. } = &rule.demand
            && let Some(program) = program(run).filter(|program| !local.finds(program))
        {
            report.say(
                Found::Problem,
                &format!("{} runs `{program}`, which is not found here", rule.id),
            );
        }
    }
    match &config.oracle {
        Some(named) if named.name != "jev" => report.say(
            Found::Problem,
            &format!(
                "[oracle] uses {}, and the only oracle in this build is jev",
                named.name
            ),
        ),
        Some(_) if !std::env::var(oracle::KEY).is_ok_and(|key| !key.is_empty()) => report.say(
            Found::Worth,
            &format!(
                "[oracle] is set and {} is not, so rules that ask a question warn instead of being judged",
                oracle::KEY
            ),
        ),
        Some(_) => report.say(Found::Fine, &format!("the oracle's key is in {}", oracle::KEY)),
        None => {}
    }
    let first = match crate::check::reached(config) {
        Ok(first) => first,
        Err(error) => {
            report.say(Found::Problem, &error);
            return;
        }
    };
    match Forge::of(&first) {
        Ok(Forge::Github(github)) => {
            let how = if github.through_the_cli() {
                "through the GitHub CLI"
            } else {
                "with the token in GITHUB_TOKEN or GH_TOKEN"
            };
            if github.through_the_cli() && !local.finds("gh") {
                report.say(
                    Found::Problem,
                    "neither GITHUB_TOKEN nor GH_TOKEN is set and the GitHub CLI (gh) is not installed, so GitHub cannot be reached",
                );
                return;
            }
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
            let judging = read_rules(report, &forge);
            if let Forge::Github(github) = &forge {
                match github.access() {
                    Ok(access) => {
                        if WRITES.contains(&access.permission.as_str()) {
                            report.say(
                                Found::Fine,
                                &format!("you may write to {repository}, so records and landings are yours to make"),
                            );
                        } else {
                            report.say(
                                Found::Problem,
                                &format!(
                                    "you may only {} {repository}; records written from here do not count, and nothing lands",
                                    access.permission.to_lowercase()
                                ),
                            );
                        }
                        let people = approvers(judging.as_ref().unwrap_or(config));
                        if let Some(login) = access.login {
                            let mut lands: Vec<&str> = people
                                .iter()
                                .filter(|(person, _)| person.eq_ignore_ascii_case(&login))
                                .map(|(_, lands)| lands.as_str())
                                .collect();
                            lands.dedup();
                            for lands in lands {
                                report.say(
                                    Found::Worth,
                                    &format!(
                                        "{login}, the account GitHub is reached as here, is one of the people whose approval lands {lands}; an agent that runs mergelint with it can approve as a person, so give agents an account of their own"
                                    ),
                                );
                            }
                        }
                    }
                    Err(error) => report.say(
                        Found::Problem,
                        &format!("what you may do in {repository} could not be read: {error}"),
                    ),
                }
            }
        }
        Ok(forge) => {
            report.say(Found::Fine, "the forge is the command [forge] names");
            if crate::check::forged_here(config) {
                report.say(
                    Found::Worth,
                    "that command is the one mergelint.toml here names, since git shows no mergelint.toml on the default branch (refs/remotes/origin/HEAD); until one lands there, any checkout's own command runs, so check no one else's change here, and run `git fetch` if the default branch has one",
                );
            }
            read_rules(report, &forge);
        }
        Err(error) => report.say(Found::Problem, &error),
    }
}

fn read_rules(report: &mut Report, forge: &Forge) -> Option<Config> {
    match forge.rules().rules() {
        Ok(Some(text)) => match mergelint_config::parse(&text) {
            Ok(rules) => {
                report.say(
                    Found::Fine,
                    "the default branch's mergelint.toml is read, and judges every change",
                );
                Some(rules)
            }
            Err(error) => {
                report.say(
                    Found::Problem,
                    &format!("mergelint.toml on the default branch: {error}"),
                );
                None
            }
        },
        Ok(None) => {
            report.say(
                Found::Worth,
                "the default branch has no mergelint.toml yet, so the one here judges changes until it lands",
            );
            None
        }
        Err(error) => {
            report.say(Found::Problem, &error.to_string());
            None
        }
    }
}

fn approvers(config: &Config) -> Vec<(String, String)> {
    let deciding = |rule: &RuleId| format!("a change {rule} keeps for a person to decide");
    let named = config
        .levels
        .iter()
        .filter(|level| level.severity != Severity::Off)
        .flat_map(|level| {
            mergelint_plugin_mergelint::approvers(&level.options)
                .into_iter()
                .map(|person| (person.to_owned(), deciding(&level.rule)))
                .collect::<Vec<_>>()
        });
    let on = |rule: &RuleId, own: Severity| {
        config
            .levels
            .iter()
            .rev()
            .find(|level| &level.rule == rule)
            .map_or(own, |level| level.severity)
            != Severity::Off
    };
    let declared = config
        .declared
        .iter()
        .filter(|rule| on(&rule.id, rule.severity))
        .flat_map(|rule| match &rule.demand {
            Demand::Approval(people) => people
                .iter()
                .map(|person| (person.clone(), deciding(&rule.id)))
                .collect(),
            _ => Vec::new(),
        });
    named.chain(declared).collect()
}

#[derive(Default)]
struct Word {
    text: String,
    quoted: bool,
    assigns: bool,
}

impl Word {
    fn take(&mut self) -> Option<Self> {
        let taken = std::mem::take(self);
        (!taken.text.is_empty() || taken.quoted).then_some(taken)
    }
}

fn program(command: &str) -> Option<String> {
    let mut words: Vec<Word> = Vec::new();
    let mut word = Word::default();
    let mut open: Option<char> = None;
    for letter in command.chars() {
        match (open, letter) {
            (Some(quote), _) if letter == quote => open = None,
            (Some('"'), '\\' | '$' | '`') => return None,
            (Some(_), _) => word.text.push(letter),
            (None, '"' | '\'') => {
                open = Some(letter);
                word.quoted = true;
            }
            (None, '=') if !word.quoted && !word.assigns && is_variable(&word.text) => {
                word.assigns = true;
                word.text.push(letter);
            }
            (None, _) if letter.is_whitespace() => {
                words.extend(word.take());
                if words.iter().any(|word| !word.assigns) {
                    break;
                }
            }
            (None, _) if "$`()[]{};|&<>*?!~\\#".contains(letter) => return None,
            (None, _) => word.text.push(letter),
        }
    }
    if open.is_some() {
        return None;
    }
    words.extend(word.take());
    words
        .into_iter()
        .find(|word| !word.assigns)
        .map(|word| word.text)
        .filter(|text| !text.is_empty())
}

fn is_variable(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
}

fn counted(number: usize, what: &str) -> String {
    match number {
        1 => format!("1 {what}"),
        _ => format!("{number} {what}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::program;

    #[test]
    fn the_program_of_a_command_is_read_as_the_shell_reads_its_first_word() {
        for (command, expected) in [
            ("pnpm vitest run", Some("pnpm")),
            ("CI=1 true", Some("true")),
            ("A=1 B=two make check", Some("make")),
            ("\"/opt/my tools/check\" --all", Some("/opt/my tools/check")),
            ("'my tool' arg", Some("my tool")),
            ("make check | tee out.log", Some("make")),
            ("echo hi; true", Some("echo")),
            ("(cd ui && pnpm test)", None),
            ("$HOME/bin/check", None),
            ("\"$TOOL\" run", None),
            ("FOO=bar", None),
            ("CI=\"1\" true", Some("true")),
            ("RUSTFLAGS=\"-D warnings\" cargo build", Some("cargo")),
            ("A='x y' B=2 make", Some("make")),
            ("\"A=1\" run", Some("A=1")),
            ("1A=2 run", Some("1A=2")),
            ("\"unclosed", None),
            ("", None),
        ] {
            assert_eq!(program(command).as_deref(), expected, "{command}");
        }
    }
}
