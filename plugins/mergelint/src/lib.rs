mod lines;

use mergelint_engine::{
    Asked, Fact, Judgment, Plugin, PresetDefinition, RuleDefinition, approved, either,
};
use mergelint_model::{
    BUILT_ON_AT_MOST, Change, Found, NO_VERDICT, Options, Outcome, Record, RecordKind, Setting,
    SettingKind, Severity, Unfounded, Verdict, Wanted,
};

pub fn plugin() -> Plugin {
    Plugin {
        name: "mergelint",
        rules: vec![
            RuleDefinition {
                name: "checks-pass-at-head",
                summary: "Every check the change needs passed at its head, recorded all at once or one by one.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(checks_pass_at_head),
            },
            RuleDefinition {
                name: "ci-passes",
                summary: "Every CI check the forge reports for the change's head passed.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(ci_passes),
            },
            RuleDefinition {
                name: "verdict-covers-head",
                summary: "The newest verdict recorded at the change's head passes.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(verdict_covers_head),
            },
            RuleDefinition {
                name: "records-hold-together",
                summary: "Every record on the change can be read.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(records_hold_together),
            },
            RuleDefinition {
                name: "rules-not-loosened",
                summary: "A change that loosens the rules in mergelint.toml is merged by a person, not landed, unless one of the people named approves it at its head.",
                options: &[("people", SettingKind::Text)],
                reads: &[Fact::Loosening],
                judgment: Judgment::Facts(rules_not_loosened),
            },
            RuleDefinition {
                name: "not-draft",
                summary: "A pull request still marked as a draft does not merge.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(not_draft),
            },
            RuleDefinition {
                name: "not-held",
                summary: "A change carrying a label that holds it does not merge.",
                options: &[("labels", SettingKind::Text)],
                reads: &[],
                judgment: Judgment::Facts(not_held),
            },
            RuleDefinition {
                name: "targets-default-branch",
                summary: "A pull request merges into the default branch.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(targets_default_branch),
            },
            RuleDefinition {
                name: "conventional-title",
                summary: "The title is a type, an optional scope and a summary, as in Conventional Commits: `fix(list): stop the flicker`.",
                options: &[
                    ("types", SettingKind::Text),
                    ("scope", SettingKind::Flag),
                    ("breaking", SettingKind::Flag),
                ],
                reads: &[],
                judgment: Judgment::Facts(conventional_title),
            },
            RuleDefinition {
                name: "small-change",
                summary: "The change touches no more paths than the repository allows.",
                options: &[("max_paths", SettingKind::Number)],
                reads: &[],
                judgment: Judgment::Facts(small_change),
            },
            RuleDefinition {
                name: "up-to-date",
                summary: "The head has every commit of the default branch, or all but as many as the repository allows.",
                options: &[("behind_at_most", SettingKind::Number)],
                reads: &[Fact::Behind],
                judgment: Judgment::Facts(up_to_date),
            },
            RuleDefinition {
                name: "tests-not-skipped",
                summary: "No line the change adds keeps a test from running: skipped, ignored, or focused so that the rest are left out.",
                options: &[("people", SettingKind::Text)],
                reads: &[Fact::Lines],
                judgment: Judgment::Facts(lines::tests_not_skipped),
            },
            RuleDefinition {
                name: "tests-not-removed",
                summary: "The change takes away no more tests than it adds.",
                options: &[("people", SettingKind::Text)],
                reads: &[Fact::Lines],
                judgment: Judgment::Facts(lines::tests_not_removed),
            },
            RuleDefinition {
                name: "lints-not-silenced",
                summary: "No line the change adds silences a linter or a type checker.",
                options: &[("people", SettingKind::Text)],
                reads: &[Fact::Lines],
                judgment: Judgment::Facts(lines::lints_not_silenced),
            },
            RuleDefinition {
                name: "one-behaviour",
                summary: "The description describes one change in behaviour, not several.",
                options: &[],
                reads: &[],
                judgment: Judgment::Answer(Asked {
                    ask: "Does this pull request description describe a single change in behaviour, counting the tests and documentation that go with it as part of that change, rather than several changes that could each stand alone?",
                    otherwise: "the description describes several changes that could each stand alone",
                    action: Some(
                        "split the change into pull requests that each change one behaviour, and land them one by one",
                    ),
                    state: description,
                }),
            },
        ],
        presets: vec![PresetDefinition {
            name: "recommended",
            levels: &[
                ("mergelint/checks-pass-at-head", Severity::Error),
                ("mergelint/verdict-covers-head", Severity::Error),
                ("mergelint/records-hold-together", Severity::Warn),
                ("mergelint/rules-not-loosened", Severity::Error),
            ],
        }],
    }
}

fn checks_pass_at_head(change: &Change, _: &Options, wanted: &Wanted) -> Vec<Found> {
    let at_head: Vec<&Record> = change
        .records
        .iter()
        .filter(|record| {
            record.sha == change.head && matches!(record.kind, RecordKind::Checks { .. })
        })
        .collect();
    let passed = |record: &Record| matches!(record.kind, RecordKind::Checks { passed: true });
    let one_by_one = at_head.iter().any(|record| record.scope.check.is_some());
    if !one_by_one || wanted.checks.is_empty() {
        let about_every_check = at_head
            .iter()
            .rev()
            .find(|record| record.scope.check.is_none())
            .or(at_head.last());
        return match about_every_check {
            Some(record) if passed(record) => Vec::new(),
            Some(_) => vec![Found::author(
                format!("the newest checks at head {} failed", change.head),
                "fix what the checks found, push, then run `mergelint check <change>`",
            )],
            None => vec![Found::author(
                format!("no checks were recorded at head {}", change.head),
                "run `mergelint check <change>` in a clean checkout of the head",
            )],
        };
    }
    let mut failed = Vec::new();
    let mut missing = Vec::new();
    for name in &wanted.checks {
        let covering = at_head.iter().rev().find(|record| {
            record
                .scope
                .check
                .as_deref()
                .is_none_or(|check| check == name)
        });
        match covering {
            Some(record) if passed(record) => {}
            Some(_) => failed.push(name.as_str()),
            None => missing.push(name.as_str()),
        }
    }
    let mut found = Vec::new();
    if !failed.is_empty() {
        found.push(Found::author(
            format!(
                "the newest checks at head {} failed: {}",
                change.head,
                failed.join(", ")
            ),
            &format!(
                "fix what they found, push, then run `mergelint check <change> --only {}`",
                failed.join(",")
            ),
        ));
    }
    if !missing.is_empty() {
        found.push(Found::author(
            format!(
                "no checks were recorded at head {} for: {}",
                change.head,
                missing.join(", ")
            ),
            &format!(
                "run `mergelint check <change> --only {}` in a clean checkout of the head, where they can run",
                missing.join(",")
            ),
        ));
    }
    found
}

fn ci_passes(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    if change.ci.is_empty() {
        return vec![Found::nobody(format!(
            "the forge reports no CI checks for head {}",
            change.head
        ))];
    }
    change
        .ci
        .iter()
        .filter_map(|check| match check.outcome {
            Outcome::Passed => None,
            Outcome::Failed => Some(Found::author(
                format!("the CI check \"{}\" failed", check.name),
                "fix what makes that CI check fail and push",
            )),
            Outcome::Pending => Some(Found::nobody(format!(
                "the CI check \"{}\" has not finished",
                check.name
            ))),
        })
        .collect()
}

const UNASKED: &str = "Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?";

fn at_depth(depth: Option<&String>, ask: Option<&String>) -> String {
    let ask = ask.map_or(UNASKED, String::as_str);
    match depth {
        Some(depth) => format!(" at the depth `{depth}` ({ask})"),
        None => format!(" ({ask})"),
    }
}

fn asked_of_the_verifier(change: &Change, wanted: &Wanted, place: &str) -> String {
    let what = match &wanted.since {
        Some(since) => format!(
            "{}, {}{place}{}",
            match change.verdict_at(&since.after).map(|record| &record.kind) {
                Some(RecordKind::Verdict(Verdict::Fail)) => format!(
                    "read the FAIL at {}, verify that what it found is put right and what changed since it",
                    since.after
                ),
                _ => format!(
                    "read the verdict at {} and verify what changed since it",
                    since.after
                ),
            },
            match since.commits {
                1 => "1 commit".to_owned(),
                more => format!("{more} commits"),
            },
            match since.depth.as_deref() {
                Some(NO_VERDICT) =>
                    " in files that ask for no verification of their own".to_owned(),
                _ => at_depth(since.depth.as_ref(), since.ask.as_ref()),
            }
        ),
        None => format!(
            "verify the head{place}{}",
            at_depth(wanted.depth.as_ref(), wanted.ask.as_ref())
        ),
    };
    let head = &change.head;
    let from = match &wanted.since {
        Some(since) => Some(format!("{}..", since.after)),
        None => change
            .span
            .as_ref()
            .and_then(|span| span.base.as_ref())
            .map(|base| format!("{base}...")),
    };
    let reading = from
        .map(|from| {
            format!(
                ", reading `git diff {from}{head}` and the messages in `git log --reverse {}{head}`",
                from.trim_end_matches('.').to_owned() + ".."
            )
        })
        .unwrap_or_default();
    format!(
        "{what}{reading}, then record it with `mergelint verdict <change> <verdict> --by <your name> --head {head}`"
    )
}

fn uncovered(change: &Change, wanted: &Wanted, newest: &Record) -> Option<String> {
    let head = &change.head;
    let Some(first) = &newest.scope.after else {
        return (!wanted.covered_at(newest.scope.depth.as_deref())).then(|| {
            format!(
                "the newest verdict at head {head} was given at the depth `{}`, which does not cover what this change asks for",
                newest.scope.depth.as_deref().unwrap_or_default()
            )
        });
    };
    if !wanted.builds_on_verdicts {
        return Some(format!(
            "the newest verdict at head {head} is about what changed since {first}, and this repository asks for the whole change to be verified"
        ));
    }
    match change.built_on(newest) {
        Err(Unfounded::Missing(at)) => Some(format!(
            "the newest verdict at head {head} builds on a verdict at {at} that is not on record, or that did not verify"
        )),
        Err(Unfounded::TooDeep) => Some(format!(
            "the newest verdict at head {head} builds on more than {BUILT_ON_AT_MOST} verdicts, one on another"
        )),
        Ok(under) => {
            let covered = std::iter::once(newest)
                .chain(under)
                .any(|record| wanted.covered_at(record.scope.depth.as_deref()));
            (!covered).then(|| {
                format!(
                    "the newest verdict at head {head} and the ones it builds on were all given at depths that do not cover what this change asks for"
                )
            })
        }
    }
}

fn verdict_covers_head(change: &Change, _: &Options, wanted: &Wanted) -> Vec<Found> {
    let newest = change.verdict_at(&change.head);
    let verdict = newest.and_then(|record| match record.kind {
        RecordKind::Verdict(verdict) => Some(verdict),
        _ => None,
    });
    match (newest, verdict) {
        (_, Some(Verdict::Fail)) => vec![Found::author(
            format!("the newest verdict at head {} is FAIL", change.head),
            "address what the verifier found and push a new commit",
        )],
        _ if !wanted.needs_verdict() => Vec::new(),
        (Some(record), Some(verdict)) if verdict.passes() => {
            match uncovered(change, wanted, record) {
                None => Vec::new(),
                Some(why) => vec![
                    Found::verifier(why, &asked_of_the_verifier(change, wanted, ""))
                        .held_by(change.verifying()),
                ],
            }
        }
        (_, Some(verdict)) => vec![
            Found::verifier(
                format!(
                    "the newest verdict at head {} is {}",
                    change.head,
                    verdict.token()
                ),
                &asked_of_the_verifier(change, wanted, " where it can be run"),
            )
            .held_by(change.verifying()),
        ],
        _ => vec![
            Found::verifier(
                format!("no verdict was recorded at head {}", change.head),
                &asked_of_the_verifier(change, wanted, ""),
            )
            .held_by(change.verifying()),
        ],
    }
}

pub fn approvers(options: &Options) -> Vec<&str> {
    match options.get("people") {
        Some(Setting::Text(people)) => people
            .split(',')
            .map(str::trim)
            .filter(|person| !person.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn rules_not_loosened(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    if change.loosens.is_empty() {
        return Vec::new();
    }
    let people = approvers(options);
    if approved(change, &people) {
        return Vec::new();
    }
    let loosens = change.loosens.join("; ");
    let message = match people.as_slice() {
        [] => format!(
            "it loosens the rules every change is judged by: {loosens}; that is a person's decision, so mergelint does not land it, and a person merges it on the forge"
        ),
        people => format!(
            "it loosens the rules every change is judged by: {loosens}; that is a person's decision, so mergelint lands it only once {} approves it on the forge at {}, and otherwise a person merges it there",
            either(people),
            change.head
        ),
    };
    vec![Found::nobody(message)]
}

fn not_draft(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    if !change.proposed.draft {
        return Vec::new();
    }
    vec![
        Found::author(
            "the pull request is still a draft".to_owned(),
            "run `mergelint ready <change>` to mark it ready for review",
        )
        .after_the_rest(),
    ]
}

const HOLDING: &str = "hold";

fn not_held(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    let holding = match options.get("labels") {
        Some(Setting::Text(labels)) => labels.as_str(),
        _ => HOLDING,
    };
    let holding: Vec<&str> = holding.split(',').map(str::trim).collect();
    change
        .proposed
        .labels
        .iter()
        .filter(|label| {
            holding
                .iter()
                .any(|holds| holds.eq_ignore_ascii_case(label))
        })
        .map(|label| Found::nobody(format!("the change is labelled {label}, which holds it")))
        .collect()
}

fn targets_default_branch(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    match (&change.proposed.into, &change.proposed.default_branch) {
        (Some(into), Some(default)) if into != default => vec![Found::author(
            format!("the pull request merges into {into}, not the default branch {default}"),
            &format!("retarget it to {default}, or land what it is stacked on first"),
        )],
        _ => Vec::new(),
    }
}

const TYPES: &str = "feat, fix, docs, style, refactor, perf, test, build, ci, chore, revert";

fn conventional_title(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    let named = match options.get("types") {
        Some(Setting::Text(types)) => listed(types),
        _ => Vec::new(),
    };
    let types = if named.is_empty() {
        listed(TYPES)
    } else {
        named
    };
    let allowed = |option: &str| !matches!(options.get(option), Some(Setting::Flag(false)));
    let (scopes, breaks) = (allowed("scope"), allowed("breaking"));
    let known = |kind: &str| types.iter().any(|known| known.eq_ignore_ascii_case(kind));
    let untyped = |title: &str| {
        let example = if scopes && breaks {
            "\"fix: stop the flicker\" or \"fix(list)!: stop the flicker\""
        } else {
            "\"fix: stop the flicker\""
        };
        format!("the title \"{title}\" does not begin with a type, as in {example}")
    };
    let title = change.title.as_str();
    let problem = match title.split_once(": ") {
        None => match title.split_once(':') {
            Some((kind, _)) if known(kind) => Some(format!(
                "the title \"{title}\" has no space after the colon that ends its type"
            )),
            _ => Some(untyped(title)),
        },
        Some((header, summary)) => {
            let (header, breaking) = match header.strip_suffix('!') {
                Some(header) => (header, true),
                None => (header, false),
            };
            let (kind, scope) = match header.split_once('(') {
                None => (header, None),
                Some((kind, scope)) => (kind, Some(scope)),
            };
            let scoped = scope.is_none_or(|scope| {
                scope
                    .strip_suffix(')')
                    .is_some_and(|scope| !scope.is_empty() && !scope.contains(['(', ')']))
            });
            let word = !kind.is_empty()
                && !kind.contains(|letter: char| letter.is_whitespace() || letter == '!');
            if !known(kind) && !word {
                Some(untyped(title))
            } else if !known(kind) {
                Some(format!(
                    "the title's type \"{kind}\" is not one of {}",
                    types.join(", ")
                ))
            } else if scope.is_some() && !scopes {
                Some(format!(
                    "the title \"{title}\" has a scope, which titles here do not take"
                ))
            } else if !scoped {
                Some(format!(
                    "the scope in the title \"{title}\" is not in one pair of parentheses after the type, as in \"fix(list): stop the flicker\""
                ))
            } else if summary.trim().is_empty() {
                Some(format!(
                    "the title \"{title}\" has no summary after its type"
                ))
            } else if breaking && !breaks {
                Some(format!(
                    "the title \"{title}\" marks a breaking change with `!`, which titles here do not take"
                ))
            } else {
                None
            }
        }
    };
    problem
        .map(|message| {
            Found::author(
                message,
                &format!(
                    "retitle the change as `type: summary`, with one of {} as the type",
                    types.join(", ")
                ),
            )
        })
        .into_iter()
        .collect()
}

fn listed(text: &str) -> Vec<&str> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect()
}

const PATHS: i64 = 30;

fn small_change(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    let limit = match options.get("max_paths") {
        Some(Setting::Number(paths)) => *paths,
        _ => PATHS,
    };
    let paths = change.paths.len();
    if i64::try_from(paths).unwrap_or(i64::MAX) <= limit {
        return Vec::new();
    }
    vec![Found::author(
        format!("the change touches {paths} paths; the limit is {limit}"),
        "split it into changes that each do one thing, and land them one by one",
    )]
}

fn up_to_date(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    let allowed = match options.get("behind_at_most") {
        Some(Setting::Number(commits)) => u64::try_from(*commits).unwrap_or_default(),
        _ => 0,
    };
    let branch = change
        .proposed
        .default_branch
        .as_deref()
        .unwrap_or("the default branch");
    match &change.proposed.behind {
        None => Vec::new(),
        Some(Err(reason)) => vec![Found::nobody(format!(
            "how many commits of {branch} the head lacks is not known: {reason}"
        ))],
        Some(Ok(behind)) if *behind <= allowed => Vec::new(),
        Some(Ok(behind)) => vec![Found::author(
            format!(
                "the head lacks {} of {branch}; this repository allows {}",
                commits(*behind),
                commits(allowed)
            ),
            &format!(
                "bring {branch} into the change, by a rebase or a merge, push, then run `mergelint check <change>`"
            ),
        )],
    }
}

fn commits(count: u64) -> String {
    match count {
        1 => "1 commit".to_owned(),
        more => format!("{more} commits"),
    }
}

fn description(change: &Change) -> String {
    format!("{}\n\n{}", change.title, change.body)
}

fn records_hold_together(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    change.rejected.iter().cloned().map(Found::nobody).collect()
}
