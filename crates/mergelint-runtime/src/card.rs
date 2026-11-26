use crate::check::Tried;
use mergelint_config::Config;
use mergelint_model::{Sha, Verdict};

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
) -> Card {
    let failed = tried.failed.len();
    let all = config.checks.len();
    let (title, outcome) = if failed == 0 {
        ("### ✅ Checks passed", "all of them passed".to_owned())
    } else {
        ("### ❌ Checks failed", format!("{failed} of {all} failed"))
    };
    let mut rows = String::new();
    for check in &config.checks {
        let result = if tried.failed.iter().any(|failed| failed.name == check.name) {
            "❌ failed"
        } else if tried.reused.contains(&check.name) {
            "✅ passed (not run again: these exact files had already passed)"
        } else {
            "✅ passed"
        };
        rows.push_str(&format!(
            "| `{}` | {} | {result} |\n",
            check.name,
            cell(&check.run)
        ));
    }
    let mut text = hidden(lines);
    text.push_str(&format!(
        "{title}\n\nThe checks this repository declares in `mergelint.toml` were run on commit `{}`, and {outcome}.\n\n| Check | Command | Result |\n| --- | --- | --- |\n{rows}\n",
        short(head)
    ));
    if failed > 0 {
        text.push_str(
            "The output is not posted here, because logs can hold secrets. To see it, run `mergelint check` in a checkout of this commit.\n\n",
        );
    }
    if let Some(author) = author {
        text.push_str(&format!("The author of this change is `{author}`.\n\n"));
    }
    Card {
        main: text,
        footer: footer("check", head, " A new commit needs the checks again."),
    }
}

pub fn verdict(
    line: String,
    head: &Sha,
    verdict: Verdict,
    by: Option<&str>,
    notes: Option<&str>,
) -> Card {
    let (mark, found) = match verdict {
        Verdict::Pass => ("✅", "found that it holds"),
        Verdict::PassWithNotes => ("✅", "found that it holds, with notes that do not block it"),
        Verdict::Fail => ("❌", "found that it does not hold"),
        Verdict::CannotRun => (
            "⚠️",
            "could not run what was needed to verify it. This is not a pass",
        ),
        Verdict::NotRun => ("⚠️", "did not try to verify it. This is not a pass"),
    };
    let who = by.map_or_else(
        || "The account that wrote this comment".to_owned(),
        |name| format!("`{name}`"),
    );
    Card {
        main: format!(
            "{}### {mark} Verdict: {}\n\n{who} verified commit `{}` and {found}.\n\n{}",
            hidden(&[line]),
            verdict.token(),
            short(head),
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
