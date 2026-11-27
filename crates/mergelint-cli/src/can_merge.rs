use crate::forge::Forge;
use crate::oracle;
use crate::plugins;
use mergelint_engine::{Next, Report, next};
use mergelint_model::{Role, Severity};
use mergelint_runtime::{Outside, judge as judge_change};
use std::fs;

const FILE: &str = "mergelint.toml";

pub fn judge(reference: &str) -> Result<Report, String> {
    let text = fs::read_to_string(FILE)
        .map_err(|error| format!("{FILE} could not be read in this directory: {error}"))?;
    let config = mergelint_config::parse(&text).map_err(|error| format!("{FILE}: {error}"))?;
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let forge = Forge::of(&config)?;
    let reference = &crate::forge::resolved(reference)?;
    let jev = oracle::of(&config)?;
    let outside = Outside {
        changes: forge.changes(),
        oracle: oracle::port(&jev),
    };
    judge_change(outside, reference, &registry, &config).map_err(|error| match error {
        mergelint_runtime::JudgeError::Rules(error) => format!("{FILE}: {error}"),
        mergelint_runtime::JudgeError::Source(error) => error.to_string(),
    })
}

pub fn render_findings(report: &Report) -> String {
    let mut text = String::new();
    for finding in &report.findings {
        let level = match finding.severity {
            Severity::Error => "error",
            Severity::Warn | Severity::Off => "warn ",
        };
        text.push_str(&format!("{level}  {}  {}\n", finding.rule, finding.message));
    }
    text
}

pub fn render(report: &Report) -> String {
    let mut text = render_findings(report);
    text.push_str(if report.blocked() {
        "cannot merge\n"
    } else {
        "can merge\n"
    });
    text
}

pub fn role(word: &str) -> Option<Role> {
    match word {
        "author" => Some(Role::Author),
        "verifier" => Some(Role::Verifier),
        _ => None,
    }
}

fn named(role: Role) -> &'static str {
    match role {
        Role::Author => "author",
        Role::Verifier => "verifier",
        Role::Nobody => "nobody",
    }
}

pub fn held(holder: &str, reference: &str) -> String {
    format!(
        "`{holder}` started verifying this head; take it over with `mergelint verify-start {reference} --by <your name> --take-over` only if they have stopped"
    )
}

pub fn render_next(
    report: &Report,
    reference: &str,
    asking: Option<Role>,
    by: Option<&str>,
) -> String {
    match (next(report), asking) {
        (Next::Done, _) => "done: can merge\n".to_owned(),
        (Next::Wait { because }, _) => format!("wait: {because}\n"),
        (
            Next::Do {
                who,
                action,
                because,
                held_by,
            },
            asking,
        ) => {
            let action = action
                .replace("<change>", reference)
                .replace("<your name>", by.unwrap_or("<your name>"));
            let holder = held_by.map(|holder| holder.to_string());
            match (asking, holder) {
                (None, Some(holder)) => {
                    format!(
                        "{}: {action} ({because}; `{holder}` has started)\n",
                        named(who)
                    )
                }
                (None, None) => format!("{}: {action} ({because})\n", named(who)),
                (Some(asking), Some(holder)) if asking == who && by != Some(holder.as_str()) => {
                    format!("wait: {}\n", held(&holder, reference))
                }
                (Some(asking), _) if asking == who => format!("do: {action} ({because})\n"),
                (Some(_), _) => format!("wait: the {} acts first: {action}\n", named(who)),
            }
        }
    }
}
