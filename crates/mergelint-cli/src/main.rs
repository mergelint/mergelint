mod audit;
mod can_merge;
mod check;
mod doctor;
mod forge;
mod init;
mod oracle;
mod plugins;
mod record;
mod stats;
mod update;

use mergelint_model::Sha;
use std::io::{self, Write};
use std::process::ExitCode;

const SKILL: &str = include_str!("../../../skills/mergelint.md");

const USAGE: &str = "Usage: mergelint <command>

A <change> is a pull request (its number, URL or branch) or a commit (its full
hash or URL, or HEAD for the commit checked out here).

Commands:
  init [--extends <preset>]... [--check <name>=<command>]...
                            Write a first mergelint.toml here
  check [--only <names>] [--fresh] [--show]
                            Run the checks in mergelint.toml; record nothing.
                            A check that passed on these exact files is not run
                            again unless --fresh is given. --show prints what
                            the passing checks printed too
  check <change> [--by <name>] [--replaces <commit>] [--only <names>] [--fresh] [--show]
          [--outside]
                            Run them on the change's head and record the result;
                            --by also records who the author is, --replaces which
                            earlier commit this one is the same change as, after
                            a rebase, --only runs and records only the checks
                            named, joined by commas, for a machine that runs
                            those. A pull request opened by an account that may
                            not write here is not run without --outside, which
                            a person decides on
  submit <change> --by <name>
                            Record who the author of the change is
  verdict <change> <verdict> [--by <name>] [--notes <file>] [--whole]
          [--head <commit>]
                            Record a verdict at the change's head:
                            PASS, PASS+NOTES, FAIL, cannot-run or not-run.
                            --notes puts the file's text, what was verified and
                            how, in the same comment. --whole says the whole
                            change was verified, where the repository would let
                            the verdict build on an earlier one. --head names
                            the head that was verified, by its full hash, so no
                            checkout of it is needed
  verify-start <change> --by <name> [--take-over]
                            Record that <name> has started verifying the head,
                            so that another verifier waits; says no when someone
                            else already has
  can-merge <change> [--json] [--at land]
                            Judge a change by the rules in the default branch's
                            mergelint.toml; --json prints the findings as JSON,
                            --at land runs the rules left for land too, as land
                            would, and merges nothing
  ready <change>            Mark a draft pull request ready for review once nothing
                            the author or a verifier owes stops it
  land <change> [--by <name>] [--message-file <file> | --message-command <command>]
       [--head <commit>] [--onto <commit>]
                            Judge it the same way and, only when it can merge,
                            merge it: a pull request at exactly the head that
                            was judged, a commit by moving the default branch
                            forward to it. Records that it landed. The file's
                            first line is the title of the commit a pull
                            request lands as and the rest its message, followed
                            by the records as trailers; the command prints that
                            text once the change is judged for the last time,
                            given the change as JSON. --head names the head
                            to land, and nothing lands when the change's head
                            is another; --onto names the commit the branch it
                            lands on is to be at, and nothing lands when that
                            branch is at another
  next <change> [--as author|verifier] [--by <name>] [--json]
                            The one next thing to do for the change; --by is
                            who asks, for a verifier who has started; --json
                            prints it as JSON
  audit [--limit <n>]       Judge the last changes that reached the default branch,
                            with or without a pull request, by today's rules
  stats [--limit <n>] [--json] [--compare <commit> | --check]
                            How the last changes that reached the default
                            branch went: verdicts that failed first, time from
                            the first checks to landing, the files most touched,
                            what the checks cost and catch, reverts, CI that
                            failed after landing; --compare splits them at a
                            commit, --check weighs them against [budget]
  rules                     List the rules and presets the installed plugins define
  doctor                    Say what is set up here and what is not: git, mergelint.toml,
                            the commands it runs, the forge and what you may do there
  update [--check]          Install the newest release of mergelint in place of this one,
                            after checking its SHA-256 and that it runs; --check only says
                            whether there is one
  skill                     Print the skill that teaches an agent these commands, as
                            this version of mergelint has it
  help [<command> | config] Print this, or only how <command> is used, as
                            <command> --help does; config prints every key
                            mergelint.toml can hold, with what it does
  --version                 Print the version
";

const NO: u8 = 1;
const USAGE_ERROR: u8 = 2;
const COULD_NOT_RUN: u8 = 3;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if words.iter().any(|word| word.trim().is_empty()) {
        return fail(
            "mergelint: an argument is empty; name the change, or use HEAD for the commit checked out here\n",
            USAGE_ERROR,
        );
    }
    if let [command, rest @ ..] = words.as_slice()
        && rest.iter().any(|word| ["--help", "-h"].contains(word))
    {
        return help(command);
    }
    match words.as_slice() {
        ["help" | "--help" | "-h"] => say(USAGE),
        ["help" | "--help" | "-h", "config"] => say(mergelint_config::REFERENCE),
        ["help" | "--help" | "-h", command] => help(command),
        ["--version"] => say(&format!("mergelint {}\n", env!("CARGO_PKG_VERSION"))),
        ["skill"] => say(SKILL),
        ["update"] => told(update::run(true)),
        ["update", "--check"] => told(update::run(false)),
        ["doctor"] => {
            let (text, fine) = doctor::run();
            answer(&text, fine)
        }
        ["rules"] => match rules() {
            Ok(text) => say(&text),
            Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
        },
        ["can-merge", rest @ ..] => {
            let Some((given, plain)) = options(rest, &["--at"], &["--json"]) else {
                return fail(USAGE, USAGE_ERROR);
            };
            let [reference] = plain.as_slice() else {
                return fail(USAGE, USAGE_ERROR);
            };
            let landing = match given.value("--at") {
                None => false,
                Some("land") => true,
                Some(_) => return fail(USAGE, USAGE_ERROR),
            };
            match can_merge::judge_at(reference, landing) {
                Ok(judged) => {
                    let text = if given.has("--json") {
                        can_merge::render_json(&judged)
                    } else {
                        can_merge::render(&judged.report)
                    };
                    answer(&text, !judged.report.blocked())
                }
                Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
            }
        }
        ["init", rest @ ..] => match init::asked(rest) {
            Some((extends, checks)) => told(init::run(&extends, &checks)),
            None => fail(USAGE, USAGE_ERROR),
        },
        ["stats", rest @ ..] => {
            let Some((given, plain)) =
                options(rest, &["--limit", "--compare"], &["--json", "--check"])
            else {
                return fail(USAGE, USAGE_ERROR);
            };
            let limit = match given.value("--limit").map(str::parse::<usize>) {
                None => 30,
                Some(Ok(limit)) if (1..=200).contains(&limit) => limit,
                Some(_) => return fail(USAGE, USAGE_ERROR),
            };
            if !plain.is_empty() || (given.has("--check") && given.value("--compare").is_some()) {
                return fail(USAGE, USAGE_ERROR);
            }
            let asked = stats::Asked {
                limit,
                json: given.has("--json"),
                compare: given.value("--compare"),
                check: given.has("--check"),
            };
            match stats::run(&asked) {
                Ok((text, fine)) => answer(&text, fine),
                Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
            }
        }
        ["audit"] => told(audit::run(30)),
        ["audit", "--limit", limit] => match limit.parse::<usize>() {
            Ok(limit) if (1..=200).contains(&limit) => told(audit::run(limit)),
            _ => fail(USAGE, USAGE_ERROR),
        },
        ["next", rest @ ..] => {
            let Some((given, plain)) = options(rest, &["--as", "--by"], &["--json"]) else {
                return fail(USAGE, USAGE_ERROR);
            };
            let render = if given.has("--json") {
                can_merge::render_next_json
            } else {
                can_merge::render_next
            };
            let role = match given.value("--as").map(can_merge::role) {
                Some(None) => return fail(USAGE, USAGE_ERROR),
                Some(role) => role,
                None => None,
            };
            match plain.as_slice() {
                [reference] => told(forge::resolved(reference).and_then(|reference| {
                    can_merge::judge(&reference)
                        .map(|judged| render(&judged.report, &reference, role, given.value("--by")))
                })),
                _ => fail(USAGE, USAGE_ERROR),
            }
        }
        ["ready", reference] if !reference.starts_with('-') => match record::ready(reference) {
            Ok(mergelint_runtime::Readying::Marked(head)) => {
                say(&format!("marked ready for review at {head}\n"))
            }
            Ok(mergelint_runtime::Readying::NotDraft) => {
                say("it is not a draft; nothing was changed\n")
            }
            Ok(mergelint_runtime::Readying::Refused(report)) => {
                say(&format!(
                    "{}not marked ready: something above is still owed\n",
                    can_merge::render_findings(&report)
                ));
                ExitCode::from(NO)
            }
            Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
        },
        ["land", rest @ ..] => {
            let Some((given, plain)) = options(
                rest,
                &[
                    "--by",
                    "--message-file",
                    "--message-command",
                    "--head",
                    "--onto",
                ],
                &[],
            ) else {
                return fail(USAGE, USAGE_ERROR);
            };
            let [reference] = plain.as_slice() else {
                return fail(USAGE, USAGE_ERROR);
            };
            let head = match full_hash(given.value("--head"), "--head", "the head to land") {
                Ok(head) => head,
                Err(code) => return code,
            };
            let onto = match full_hash(
                given.value("--onto"),
                "--onto",
                "the commit the branch it lands on is at",
            ) {
                Ok(onto) => onto,
                Err(code) => return code,
            };
            let message = match (
                given.value("--message-file"),
                given.value("--message-command"),
            ) {
                (Some(_), Some(_)) => {
                    return fail(
                        "mergelint: --message-file and --message-command each give the message; give one\n",
                        USAGE_ERROR,
                    );
                }
                (Some(file), None) => Some(record::MessageFrom::File(file)),
                (None, Some(command)) => Some(record::MessageFrom::Command(command)),
                (None, None) => None,
            };
            match record::land(
                reference,
                given.value("--by"),
                message,
                head.as_ref(),
                onto.as_ref(),
            ) {
                Ok(mergelint_runtime::Landing::Refused(report)) => {
                    say(&format!(
                        "{}nothing was landed\n",
                        can_merge::render(&report)
                    ));
                    ExitCode::from(NO)
                }
                Ok(mergelint_runtime::Landing::Landed {
                    head,
                    landed_as,
                    receipt,
                    warned,
                }) => {
                    let recorded = match receipt {
                        Ok(()) => "; recorded",
                        Err(why) => {
                            note(&format!(
                                "mergelint: the change is landed, but that could not be recorded on it: {why}\n"
                            ));
                            ""
                        }
                    };
                    let landed = if landed_as == head {
                        format!("landed {head}{recorded}\n")
                    } else {
                        format!("landed {head} as {landed_as}{recorded}\n")
                    };
                    say(&(can_merge::render_findings(&warned) + &landed))
                }
                Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
            }
        }
        ["verify-start", rest @ ..] => {
            let Some((given, plain)) = options(rest, &["--by"], &["--take-over"]) else {
                return fail(USAGE, USAGE_ERROR);
            };
            match (plain.as_slice(), given.value("--by")) {
                ([reference], Some(by)) => {
                    let reference = match forge::resolved(reference) {
                        Ok(reference) => reference,
                        Err(problem) => {
                            return fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN);
                        }
                    };
                    match record::start(&reference, by, given.has("--take-over")) {
                        Ok(started) => match record::render_started(&started, &reference, by) {
                            Ok(text) => answer(
                                &text,
                                !matches!(started.hold, mergelint_runtime::Hold::Theirs(_)),
                            ),
                            Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
                        },
                        Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
                    }
                }
                _ => fail(USAGE, USAGE_ERROR),
            }
        }
        ["verdict", rest @ ..] => {
            let Some((given, plain)) = options(rest, &["--by", "--notes", "--head"], &["--whole"])
            else {
                return fail(USAGE, USAGE_ERROR);
            };
            let head = match full_hash(
                given.value("--head"),
                "--head",
                "the head that was verified",
            ) {
                Ok(head) => head,
                Err(code) => return code,
            };
            match plain.as_slice() {
                [reference, token] if mergelint_model::Verdict::parse(token).is_none() => fail(
                    &format!(
                        "mergelint: {token} is not a verdict for {reference}; use PASS, PASS+NOTES, FAIL, cannot-run or not-run\n"
                    ),
                    USAGE_ERROR,
                ),
                [reference, token] => told(record::verdict(
                    reference,
                    token,
                    given.value("--by"),
                    given.value("--notes"),
                    given.has("--whole"),
                    head.as_ref(),
                )),
                _ => fail(USAGE, USAGE_ERROR),
            }
        }
        ["submit", rest @ ..] => {
            let Some((given, plain)) = options(rest, &["--by"], &[]) else {
                return fail(USAGE, USAGE_ERROR);
            };
            match (plain.as_slice(), given.value("--by")) {
                ([reference], Some(by)) => told(record::submit(reference, by)),
                _ => fail(USAGE, USAGE_ERROR),
            }
        }
        ["check", rest @ ..] => {
            let Some((given, plain)) = options(
                rest,
                &["--by", "--replaces", "--only"],
                &["--fresh", "--show", "--outside"],
            ) else {
                return fail(USAGE, USAGE_ERROR);
            };
            if plain.is_empty() && (given.value("--replaces").is_some() || given.has("--outside")) {
                return fail(USAGE, USAGE_ERROR);
            }
            if given.value("--replaces").is_some() && given.value("--only").is_some() {
                return fail(
                    "mergelint: --replaces is recorded with every check, not with --only\n",
                    USAGE_ERROR,
                );
            }
            let replaces = match full_hash(
                given.value("--replaces"),
                "--replaces",
                "the commit this one replaces",
            ) {
                Ok(replaces) => replaces,
                Err(code) => return code,
            };
            let only: Option<Vec<String>> = given
                .value("--only")
                .map(|names| names.split(',').map(str::to_owned).collect());
            if let Some(wrong) = only
                .iter()
                .flatten()
                .find(|name| !mergelint_model::is_name(name))
            {
                return fail(
                    &format!(
                        "mergelint: --only takes the names of checks joined by commas, not \"{wrong}\"\n"
                    ),
                    USAGE_ERROR,
                );
            }
            match (plain.as_slice(), given.value("--by")) {
                ([], None) => match check::try_out(given.has("--fresh"), only.as_deref()) {
                    Ok(tried) => answer(
                        &check::render_tried(&tried, given.has("--show")),
                        tried.failed.is_empty(),
                    ),
                    Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
                },
                ([reference], author) => {
                    let told = mergelint_runtime::Told {
                        author,
                        replaces: replaces.as_ref(),
                        only: only.as_deref(),
                        outside: given.has("--outside"),
                    };
                    match check::record(reference, given.has("--fresh"), told) {
                        Ok(mergelint_runtime::Checking::Recorded(checked)) => answer(
                            &check::render_recorded(&checked, given.has("--show")),
                            checked.tried.failed.is_empty(),
                        ),
                        Ok(mergelint_runtime::Checking::NothingToRun(names)) => say(&format!(
                            "not run, not for the paths this change touches: {}\nnothing to run here; nothing was recorded\n",
                            names.join(", ")
                        )),
                        Err(problem) => fail(&format!("mergelint: {problem}\n"), COULD_NOT_RUN),
                    }
                }
                _ => fail(USAGE, USAGE_ERROR),
            }
        }
        _ => fail(USAGE, USAGE_ERROR),
    }
}

fn help(command: &str) -> ExitCode {
    let mut entries = String::new();
    let mut within = false;
    for line in USAGE.lines() {
        let starts = line.starts_with("  ") && !line.starts_with("   ");
        if starts {
            within = line.trim_start().split(' ').next() == Some(command);
        }
        if within {
            entries.push_str(line);
            entries.push('\n');
        }
    }
    if entries.is_empty() {
        return fail(USAGE, USAGE_ERROR);
    }
    let change = match USAGE.split("\n\n").nth(1) {
        Some(change) if entries.contains("<change>") => format!("{change}\n\n"),
        _ => String::new(),
    };
    say(&format!("Usage: mergelint {command}\n\n{change}{entries}"))
}

fn full_hash(given: Option<&str>, option: &str, of: &str) -> Result<Option<Sha>, ExitCode> {
    match given.map(|word| (word, Sha::parse(word))) {
        Some((word, Err(_))) => Err(fail(
            &format!("mergelint: {option} takes the full hash of {of}, not \"{word}\"\n"),
            USAGE_ERROR,
        )),
        Some((_, Ok(sha))) => Ok(Some(sha)),
        None => Ok(None),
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

#[derive(Debug, Default)]
struct Given<'a> {
    values: Vec<(&'a str, &'a str)>,
    flags: Vec<&'a str>,
}

impl<'a> Given<'a> {
    fn value(&self, name: &str) -> Option<&'a str> {
        self.values
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, value)| *value)
    }

    fn has(&self, name: &str) -> bool {
        self.flags.contains(&name)
    }
}

fn options<'a>(
    words: &'a [&'a str],
    valued: &[&str],
    flags: &[&str],
) -> Option<(Given<'a>, Vec<&'a str>)> {
    let mut given = Given::default();
    let mut plain = Vec::new();
    let mut rest = words.iter().copied();
    while let Some(word) = rest.next() {
        if valued.contains(&word) {
            let value = rest.next().filter(|value| !value.starts_with('-'))?;
            if given.value(word).is_some() {
                return None;
            }
            given.values.push((word, value));
        } else if flags.contains(&word) {
            given.flags.push(word);
        } else if word.starts_with('-') {
            return None;
        } else {
            plain.push(word);
        }
    }
    Some((given, plain))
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
