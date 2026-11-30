use crate::check::Tried;
use mergelint_config::Config;
use mergelint_model::{NO_VERDICT, Sha, Span, Verdict, Wanted};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    main: String,
    footer: String,
}

impl Card {
    pub fn text(&self, standing: Option<&str>) -> String {
        match standing {
            Some(standing) => format!(
                "{}**Where this stands, as of this record:** {standing}\n\n{}",
                self.main, self.footer
            ),
            None => format!("{}{}", self.main, self.footer),
        }
    }
}

fn hidden(lines: &[String]) -> String {
    format!("<!--\n{}\n-->\n", lines.join("\n"))
}

fn short(head: &Sha) -> &str {
    head.as_str().get(..12).unwrap_or(head.as_str())
}

fn commit(head: &Sha, span: Option<&Span>) -> String {
    match span {
        Some(span) if span.commits > 1 => format!(
            "commit `{}`, the last of {} commits{}",
            short(head),
            span.commits,
            span.base
                .as_ref()
                .map(|base| format!(" since `{}`", short(base)))
                .unwrap_or_default()
        ),
        _ => format!("commit `{}`", short(head)),
    }
}

fn cell(command: &str) -> String {
    let escaped = command.replace('|', "\\|").replace('\n', " ");
    if escaped.contains('`') {
        escaped
    } else {
        format!("`{escaped}`")
    }
}

fn footer(command: &str, head: &Sha, also: &str) -> String {
    format!(
        "<sub>Written by `mergelint {command}`. This comment is a record: it counts for commit {head} only.{also} `mergelint next` says what is still needed and whose move it is.</sub>\n"
    )
}

pub fn checks(
    lines: &[String],
    head: &Sha,
    config: &Config,
    tried: &Tried,
    author: Option<&str>,
    span: Option<&Span>,
    replaces: Option<&Sha>,
) -> Card {
    let failed = tried.failed.len();
    let ran =
        tried.passed.len() + tried.failed.len() + tried.reused.len() + tried.reused_by_paths.len();
    let (title, outcome) = if failed == 0 {
        ("### ✅ Checks passed", "all of them passed".to_owned())
    } else {
        ("### ❌ Checks failed", format!("{failed} of {ran} failed"))
    };
    let in_this_run = |name: &String| {
        tried
            .passed
            .iter()
            .chain(&tried.failed)
            .any(|run| &run.name == name)
            || tried.reused.contains(name)
            || tried.reused_by_paths.contains(name)
            || tried.skipped.contains(name)
    };
    let partial = config.checks.iter().any(|check| !in_this_run(&check.name));
    let mut rows = String::new();
    for check in config
        .checks
        .iter()
        .filter(|check| in_this_run(&check.name))
    {
        let took = tried
            .passed
            .iter()
            .chain(&tried.failed)
            .find(|run| run.name == check.name)
            .map(|run| format!(" in {}", spent(run.took)))
            .unwrap_or_default();
        let result = if tried.failed.iter().any(|failed| failed.name == check.name) {
            format!("❌ failed{took}")
        } else if tried.skipped.contains(&check.name) {
            "➖ not run: not for the paths this change touches".to_owned()
        } else if tried.reused.contains(&check.name) {
            "✅ passed (not run again: these exact files had already passed)".to_owned()
        } else if tried.reused_by_paths.contains(&check.name) {
            "✅ passed (not run again: the files under its paths had already passed)".to_owned()
        } else {
            format!("✅ passed{took}")
        };
        rows.push_str(&format!(
            "| `{}` | {} | {result} |\n",
            check.name,
            cell(&check.run)
        ));
    }
    let on = commit(head, span);
    let said = match (tried.skipped.is_empty(), ran) {
        _ if partial => {
            format!("Only the checks named below were run on {on}, as asked, and {outcome}.")
        }
        (true, _) => format!(
            "The checks this repository declares in `mergelint.toml` were run on {on}, and {outcome}."
        ),
        (false, 0) => format!(
            "None of the checks this repository declares in `mergelint.toml` is for the paths this change touches, so none was run on {on}."
        ),
        (false, _) => format!(
            "The checks this repository declares in `mergelint.toml` for the paths this change touches were run on {on}, and {outcome}."
        ),
    };
    let mut text = hidden(lines);
    text.push_str(&format!(
        "{title}\n\n{said}\n\n| Check | Command | Result |\n| --- | --- | --- |\n{rows}\n"
    ));
    if failed > 0 {
        text.push_str(
            "The output is not posted here, because logs can hold secrets. To see it, run `mergelint check` in a checkout of this commit.\n\n",
        );
    }
    if let Some(earlier) = replaces {
        text.push_str(&format!(
            "This commit is the change at `{}` replayed on a new base, nothing added and nothing taken away, so a verdict recorded there can carry to it where the repository lets verdicts carry.\n\n",
            short(earlier)
        ));
    }
    if let Some(author) = author {
        text.push_str(&format!("The author of this change is `{author}`.\n\n"));
    }
    Card {
        main: text,
        footer: footer("check", head, " A new commit needs the checks again."),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Said<'a> {
    pub verdict: Verdict,
    pub by: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub wanted: &'a Wanted,
}

fn built_on(wanted: &Wanted, what: &str, asked: &str) -> String {
    let Some(since) = &wanted.since else {
        return String::new();
    };
    let commits = match since.commits {
        1 => "1 commit".to_owned(),
        more => format!("{more} commits"),
    };
    let depth = match (since.depth.as_deref(), &since.ask) {
        (Some(depth), Some(ask)) => format!(" It {asked} asked for at the depth `{depth}`: {ask}"),
        (Some(depth), None) => format!(" It {asked} asked for at the depth `{depth}`."),
        (None, _) => String::new(),
    };
    format!(
        "{what} is about what changed since commit `{}`, {commits}, and builds on the verdict recorded there.{depth}\n\n",
        short(&since.after)
    )
}

fn asked(wanted: &Wanted) -> String {
    match (wanted.depth.as_deref(), &wanted.ask) {
        (None, _) => String::new(),
        _ if wanted.since.is_some() => String::new(),
        (Some(NO_VERDICT), _) => "No verdict is asked for this change.\n\n".to_owned(),
        (Some(depth), Some(ask)) => {
            format!("This change asks to be verified at the depth `{depth}`: {ask}\n\n")
        }
        (Some(depth), None) => {
            format!("This change asks to be verified at the depth `{depth}`.\n\n")
        }
    }
}

pub fn verdict(line: String, head: &Sha, given: &Said<'_>, span: Option<&Span>) -> Card {
    let Said {
        verdict,
        by,
        notes,
        wanted,
    } = *given;
    let who = by.map_or_else(
        || "The account that wrote this comment".to_owned(),
        |name| format!("`{name}`"),
    );
    let what = commit(head, span);
    let many = if span.is_some_and(|span| span.commits > 1) {
        ","
    } else {
        ""
    };
    let (mark, said) = match verdict {
        Verdict::Pass => (
            "✅",
            format!("{who} verified {what}{many} and found that it holds."),
        ),
        Verdict::PassWithNotes => (
            "✅",
            format!(
                "{who} verified {what}{many} and found that it holds, with notes that do not block it."
            ),
        ),
        Verdict::Fail => (
            "❌",
            format!("{who} verified {what}{many} and found that it does not hold."),
        ),
        Verdict::CannotRun => (
            "⚠️",
            format!("{who} could not run what was needed to verify {what}. This is not a pass."),
        ),
        Verdict::NotRun => (
            "⚠️",
            format!("{who} did not try to verify {what}. This is not a pass."),
        ),
    };
    Card {
        main: format!(
            "{}### {mark} Verdict: {}\n\n{said}\n\n{}{}{}",
            hidden(&[line]),
            verdict.token(),
            built_on(wanted, "This verdict", "was"),
            asked(wanted),
            notes
                .map(str::trim)
                .filter(|notes| !notes.is_empty())
                .map(|notes| format!("#### What was verified\n\n{notes}\n\n"))
                .unwrap_or_default()
        ),
        footer: footer("verdict", head, " A new commit needs a new verdict."),
    }
}

pub fn submitted(line: String, head: &Sha, by: &str) -> Card {
    Card {
        main: format!(
            "{}### 📝 Author: `{by}`\n\nThe author of this change is the agent named `{by}`, not the account that opened it.\n\n",
            hidden(&[line])
        ),
        footer: footer("submit", head, ""),
    }
}

pub fn started(line: String, head: &Sha, by: &str, from: Option<&str>, wanted: &Wanted) -> Card {
    let over = from
        .map(|holder| format!(", taking it over from `{holder}`"))
        .unwrap_or_default();
    Card {
        main: format!(
            "{}### 🔎 Verifying: `{by}`\n\n`{by}` has started verifying commit `{}`{over}. Another verifier waits for the verdict, or takes it over once `{by}` has stopped.\n\n{}{}",
            hidden(&[line]),
            short(head),
            built_on(wanted, "This verification", "is"),
            asked(wanted)
        ),
        footer: footer(
            "verify-start",
            head,
            " It holds until a verdict is recorded at that commit.",
        ),
    }
}

pub fn landed(
    line: String,
    head: &Sha,
    landed_as: &Sha,
    by: Option<&str>,
    warnings: usize,
) -> Card {
    let warned = match warnings {
        0 => String::new(),
        1 => " They gave 1 warning; `mergelint can-merge` shows it.".to_owned(),
        more => format!(" They gave {more} warnings; `mergelint can-merge` shows them."),
    };
    let who = by.map_or_else(
        || "The account that wrote this comment".to_owned(),
        |name| format!("`{name}`"),
    );
    let how = if landed_as == head {
        format!(
            "{who} moved the default branch forward to commit `{}`.",
            short(head)
        )
    } else {
        format!(
            "{who} merged the change at commit `{}`; it is in its base branch as `{}`.",
            short(head),
            short(landed_as)
        )
    };
    Card {
        main: format!(
            "{}### 🚀 Landed\n\n{how} The rules in `mergelint.toml` found nothing that stops it.{warned}\n\n",
            hidden(&[line])
        ),
        footer: "<sub>Written by `mergelint land`, which lands only what `mergelint can-merge` lets through, and exactly the commit it judged.</sub>\n".to_owned(),
    }
}

pub fn spent(millis: u64) -> String {
    let seconds = millis / 1000;
    match seconds {
        0 => "<1s".to_owned(),
        1..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!(
            "{}h {:02}m {:02}s",
            seconds / 3600,
            seconds % 3600 / 60,
            seconds % 60
        ),
    }
}
