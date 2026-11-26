use mergelint_model::{Level, Options, RuleId, Setting, Severity, is_name};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

pub const PREFIX: &str = "mergelint";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub extends: Vec<String>,
    pub levels: Vec<Level>,
    pub checks: Vec<CheckCommand>,
    pub prefix: String,
    pub writers: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            extends: Vec::new(),
            levels: Vec::new(),
            checks: Vec::new(),
            prefix: PREFIX.to_owned(),
            writers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCommand {
    pub name: String,
    pub run: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Syntax(String),
    InvalidRule(String),
    UnknownLevel { rule: String, level: String },
    InvalidOption { rule: String, option: String },
    InvalidCheck(String),
    InvalidPrefix(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(detail) => formatter.write_str(detail),
            Self::InvalidRule(rule) => {
                write!(formatter, "[rules] names {rule}, which is not plugin/name")
            }
            Self::UnknownLevel { rule, level } => write!(
                formatter,
                "[rules] gives {rule} the level {level}; use off, warn or error"
            ),
            Self::InvalidOption { rule, option } => write!(
                formatter,
                "[rules] gives {rule} the option {option}, which is not true, false, a whole number or a string"
            ),
            Self::InvalidPrefix(prefix) => write!(
                formatter,
                "[records] gives the prefix {prefix}, which is not lowercase words joined by hyphens"
            ),
            Self::InvalidCheck(name) => write!(
                formatter,
                "[checks.{name}] needs a name of lowercase words joined by hyphens and a command to run"
            ),
        }
    }
}

impl Error for ConfigError {}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawLevel {
    Plain(String),
    WithOptions(String, BTreeMap<String, toml::Value>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCheck {
    run: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRecords {
    prefix: Option<String>,
    #[serde(default)]
    writers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    extends: Vec<String>,
    #[serde(default)]
    rules: BTreeMap<String, RawLevel>,
    #[serde(default)]
    checks: BTreeMap<String, RawCheck>,
    records: Option<RawRecords>,
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let file: File =
        toml::from_str(text).map_err(|error| ConfigError::Syntax(error.to_string()))?;
    let mut levels = Vec::new();
    for (rule, raw) in file.rules {
        let id = RuleId::parse(&rule).map_err(|_| ConfigError::InvalidRule(rule.clone()))?;
        let (level, raw_options) = match raw {
            RawLevel::Plain(level) => (level, BTreeMap::new()),
            RawLevel::WithOptions(level, options) => (level, options),
        };
        let severity = match level.as_str() {
            "off" => Severity::Off,
            "warn" => Severity::Warn,
            "error" => Severity::Error,
            _ => return Err(ConfigError::UnknownLevel { rule, level }),
        };
        let mut options = Options::new();
        for (option, value) in raw_options {
            let setting = match value {
                toml::Value::Boolean(flag) => Setting::Flag(flag),
                toml::Value::Integer(number) => Setting::Number(number),
                toml::Value::String(words) => Setting::Text(words),
                _ => return Err(ConfigError::InvalidOption { rule, option }),
            };
            options.insert(option, setting);
        }
        levels.push(Level {
            rule: id,
            severity,
            options,
        });
    }
    let mut checks = Vec::new();
    for (name, check) in file.checks {
        if !is_name(&name) || check.run.trim().is_empty() {
            return Err(ConfigError::InvalidCheck(name));
        }
        checks.push(CheckCommand {
            name,
            run: check.run,
        });
    }
    let (prefix, writers) = match file.records {
        Some(records) => (
            records.prefix.unwrap_or_else(|| PREFIX.to_owned()),
            records.writers,
        ),
        None => (PREFIX.to_owned(), Vec::new()),
    };
    if !is_name(&prefix) {
        return Err(ConfigError::InvalidPrefix(prefix));
    }
    Ok(Config {
        extends: file.extends,
        levels,
        checks,
        prefix,
        writers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(rule: &str, severity: Severity, options: &[(&str, Setting)]) -> Level {
        Level {
            rule: RuleId::parse(rule).unwrap(),
            severity,
            options: options
                .iter()
                .map(|(name, setting)| ((*name).to_owned(), setting.clone()))
                .collect(),
        }
    }

    #[test]
    fn a_file_names_its_presets_its_levels_with_options_and_its_checks() {
        let config = parse(concat!(
            "extends = [\"pstack/recommended\"]\n\n",
            "[rules]\n",
            "\"pstack/pr-body-format\" = [\"error\", { max_lines = 60, strict = true, title = \"type: summary\" }]\n",
            "\"pstack/repro-before-fix\" = \"warn\"\n",
            "\"mergelint/verdict-covers-head\" = \"off\"\n\n",
            "[checks.test]\n",
            "run = \"pnpm vitest run\"\n",
        ))
        .unwrap();
        assert_eq!(config.extends, ["pstack/recommended"]);
        assert_eq!(
            config.levels,
            [
                level("mergelint/verdict-covers-head", Severity::Off, &[]),
                level(
                    "pstack/pr-body-format",
                    Severity::Error,
                    &[
                        ("max_lines", Setting::Number(60)),
                        ("strict", Setting::Flag(true)),
                        ("title", Setting::Text("type: summary".to_owned())),
                    ]
                ),
                level("pstack/repro-before-fix", Severity::Warn, &[]),
            ]
        );
        assert_eq!(
            config.checks,
            [CheckCommand {
                name: "test".to_owned(),
                run: "pnpm vitest run".to_owned()
            }]
        );
    }

    #[test]
    fn an_empty_file_turns_nothing_on() {
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn the_file_may_name_more_accounts_whose_records_count() {
        assert!(parse("").unwrap().writers.is_empty());
        let config = parse("[records]\nwriters = [\"our-bot\"]\n").unwrap();
        assert_eq!(config.writers, ["our-bot"]);
        assert_eq!(config.prefix, "mergelint");
    }

    #[test]
    fn records_start_with_mergelint_until_the_file_names_another_prefix() {
        assert_eq!(parse("").unwrap().prefix, "mergelint");
        assert_eq!(
            parse("[records]\nprefix = \"acme\"\n").unwrap().prefix,
            "acme"
        );
        assert_eq!(
            parse("[records]\nprefix = \"Acme Co\"\n").unwrap_err(),
            ConfigError::InvalidPrefix("Acme Co".to_owned())
        );
    }

    #[test]
    fn what_the_file_gets_wrong_is_named() {
        assert_eq!(
            parse("[rules]\n\"pstack/x\" = \"fatal\"\n").unwrap_err(),
            ConfigError::UnknownLevel {
                rule: "pstack/x".to_owned(),
                level: "fatal".to_owned()
            }
        );
        assert_eq!(
            parse("[rules]\nverdict = \"error\"\n").unwrap_err(),
            ConfigError::InvalidRule("verdict".to_owned())
        );
        assert_eq!(
            parse("[rules]\n\"pstack/x\" = [\"error\", { paths = [\"a\"] }]\n").unwrap_err(),
            ConfigError::InvalidOption {
                rule: "pstack/x".to_owned(),
                option: "paths".to_owned()
            }
        );
        for check in [
            "[checks.Test]\nrun = \"x\"\n",
            "[checks.test]\nrun = \" \"\n",
        ] {
            assert!(matches!(
                parse(check).unwrap_err(),
                ConfigError::InvalidCheck(_)
            ));
        }
        for syntax in [
            "extend = []\n",
            "[checks.test]\nrun = \"x\"\nshell = true\n",
        ] {
            assert!(matches!(parse(syntax).unwrap_err(), ConfigError::Syntax(_)));
        }
    }
}
