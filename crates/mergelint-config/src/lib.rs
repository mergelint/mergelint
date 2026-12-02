use mergelint_model::{
    DeclaredRule, Demand, Depth, Level, NO_VERDICT, Options, Part, RuleId, Runs, Setting, Severity,
    is_name,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

pub const PREFIX: &str = "mergelint";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub extends: Vec<String>,
    pub levels: Vec<Level>,
    pub declared: Vec<DeclaredRule>,
    pub checks: Vec<CheckCommand>,
    pub prefix: String,
    pub writers: Vec<String>,
    pub forge: Option<String>,
    pub oracle: Option<OracleConfig>,
    pub verify: Vec<Depth>,
    pub land_method: Option<String>,
    pub protect: Vec<String>,
    pub land_message: LandMessage,
    pub budget: Option<Budget>,
    pub builds_on_verdicts: bool,
    pub carries: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OracleConfig {
    pub name: String,
    pub model: Option<String>,
    pub url: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            extends: Vec::new(),
            levels: Vec::new(),
            declared: Vec::new(),
            checks: Vec::new(),
            prefix: PREFIX.to_owned(),
            writers: Vec::new(),
            forge: None,
            oracle: None,
            verify: Vec::new(),
            land_method: None,
            protect: vec![PROCESS.to_owned()],
            budget: None,
            land_message: LandMessage::ForgeDefault,
            builds_on_verdicts: false,
            carries: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckCommand {
    pub name: String,
    pub run: String,
    pub when: Vec<String>,
    pub reuse: Reuse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reuse {
    #[default]
    SameFiles,
    SamePaths,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Budget {
    pub failed_first_percent: Option<u32>,
    pub to_land_minutes: Option<u64>,
    pub check_minutes: Option<u64>,
    pub reverts: Option<usize>,
    pub red_after_landing: Option<usize>,
    pub unproven_checks: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LandMessage {
    #[default]
    ForgeDefault,
    Records,
    PullRequest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Syntax(String),
    InvalidRule(String),
    UnknownLevel { rule: String, level: String },
    InvalidOption { rule: String, option: String },
    InvalidCheck(String),
    EmptyCheckPattern(String),
    InvalidReuse(String),
    InvalidPrefix(String),
    InvalidForge,
    InvalidOracle,
    InvalidDeclaredRule { rule: String, problem: String },
    InvalidDepth { name: String, problem: String },
    InvalidLandMethod(String),
    EmptyProtected,
    InvalidBudget(String),
    InvalidLandMessage(String),
    InvalidReverify(String),
    InvalidCarry(String),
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
            Self::InvalidDeclaredRule { rule, problem } => {
                write!(formatter, "[rule.\"{rule}\"] {problem}")
            }
            Self::InvalidDepth { name, problem } => {
                write!(formatter, "[[verify]] the depth \"{name}\" {problem}")
            }
            Self::InvalidLandMethod(method) => write!(
                formatter,
                "[land] gives method = \"{method}\"; use merge, squash or rebase"
            ),
            Self::EmptyProtected => formatter.write_str("protect has an empty pattern"),
            Self::InvalidBudget(problem) => write!(formatter, "[budget]: {problem}"),
            Self::InvalidLandMessage(message) => write!(
                formatter,
                "[land] gives message = \"{message}\"; use records or pull-request"
            ),
            Self::InvalidCarry(carry) => write!(
                formatter,
                "[records] gives carry = \"{carry}\"; use never or same-patch"
            ),
            Self::InvalidReverify(reverify) => write!(
                formatter,
                "[records] gives reverify = \"{reverify}\"; use everything or since-last-verdict"
            ),
            Self::InvalidForge => formatter.write_str("[forge] needs a command to run"),
            Self::InvalidOracle => {
                formatter.write_str("[oracle] needs use, and its model and url may not be empty")
            }
            Self::InvalidPrefix(prefix) => write!(
                formatter,
                "[records] gives the prefix {prefix}, which is not lowercase words joined by hyphens"
            ),
            Self::InvalidCheck(name) => write!(
                formatter,
                "[checks.{name}] needs a name of lowercase words joined by hyphens and a command to run"
            ),
            Self::EmptyCheckPattern(name) => {
                write!(
                    formatter,
                    "[checks.{name}] has an empty pattern in when.paths"
                )
            }
            Self::InvalidReuse(name) => write!(
                formatter,
                "[checks.{name}] takes reuse = \"paths\" only, and only with when.paths"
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
    when: Option<RawWhen>,
    reuse: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWhen {
    paths: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRequire {
    heading: Option<String>,
    paths: Option<Vec<String>>,
    approval: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    summary: String,
    level: Option<String>,
    when: Option<RawWhen>,
    require: Option<RawRequire>,
    ask: Option<String>,
    otherwise: Option<String>,
    about: Option<String>,
    run: Option<String>,
    at: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOracle {
    #[serde(rename = "use")]
    name: String,
    model: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawForge {
    command: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRecords {
    prefix: Option<String>,
    #[serde(default)]
    writers: Vec<String>,
    reverify: Option<String>,
    carry: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLand {
    method: Option<String>,
    message: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDepth {
    name: String,
    only: Option<Vec<String>>,
    ask: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    extends: Vec<String>,
    #[serde(default)]
    rules: BTreeMap<String, RawLevel>,
    #[serde(default)]
    rule: BTreeMap<String, RawRule>,
    #[serde(default)]
    checks: BTreeMap<String, RawCheck>,
    records: Option<RawRecords>,
    forge: Option<RawForge>,
    oracle: Option<RawOracle>,
    #[serde(default)]
    verify: Vec<RawDepth>,
    #[serde(default)]
    protect: Vec<String>,
    land: Option<RawLand>,
    budget: Option<RawBudget>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBudget {
    failed_first_percent: Option<u32>,
    to_land_minutes: Option<u64>,
    check_minutes: Option<u64>,
    reverts: Option<usize>,
    red_after_landing: Option<usize>,
    unproven_checks: Option<usize>,
}

pub const PROCESS: &str = "mergelint.toml";

pub const REFERENCE: &str = include_str!("reference.toml");

fn protected(raw: Vec<String>) -> Result<Vec<String>, ConfigError> {
    if raw.iter().any(|pattern| pattern.trim().is_empty()) {
        return Err(ConfigError::EmptyProtected);
    }
    let mut protect = vec![PROCESS.to_owned()];
    protect.extend(raw.into_iter().filter(|pattern| pattern != PROCESS));
    Ok(protect)
}

fn depths(raw: Vec<RawDepth>) -> Result<Vec<Depth>, ConfigError> {
    let last = raw.len().saturating_sub(1);
    let mut depths: Vec<Depth> = Vec::new();
    for (place, depth) in raw.into_iter().enumerate() {
        let invalid = |problem: &str| ConfigError::InvalidDepth {
            name: depth.name.clone(),
            problem: problem.to_owned(),
        };
        if !is_name(&depth.name) {
            return Err(invalid("is not named in lowercase words joined by hyphens"));
        }
        if depths.iter().any(|earlier| earlier.name == depth.name) {
            return Err(invalid("is given twice"));
        }
        let only = match &depth.only {
            Some(only) if only.is_empty() => {
                return Err(invalid(
                    "has an empty only; leave only out for the depth every other change gets",
                ));
            }
            Some(only) if only.iter().any(|pattern| pattern.trim().is_empty()) => {
                return Err(invalid("has an empty pattern in only"));
            }
            Some(only) => only.clone(),
            None if place != last => {
                return Err(invalid(
                    "has no only, so it takes every change and the depths after it can never apply; put it last",
                ));
            }
            None => Vec::new(),
        };
        if depth.name == NO_VERDICT && place != 0 {
            return Err(invalid(
                "asks for no verdict, which is the lightest there is; put it first",
            ));
        }
        if depth.name == NO_VERDICT && only.is_empty() {
            return Err(invalid(
                "asks for no verdict and has no only, so no change would ever need one; give it an only, or turn mergelint/verdict-covers-head off",
            ));
        }
        if depth.name == NO_VERDICT && depth.ask.is_some() {
            return Err(invalid("asks for no verdict, so it has nothing to ask"));
        }
        if depth
            .ask
            .as_deref()
            .is_some_and(|ask| ask.trim().is_empty() || ask.contains('\n'))
        {
            return Err(invalid("needs an ask of one line, or none"));
        }
        depths.push(Depth {
            name: depth.name,
            only,
            ask: depth.ask.map(|ask| ask.trim().to_owned()),
        });
    }
    Ok(depths)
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
        let Some(severity) = severity(&level) else {
            return Err(ConfigError::UnknownLevel { rule, level });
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
    let mut declared = Vec::new();
    for (rule, raw) in file.rule {
        let invalid = |problem: &str| ConfigError::InvalidDeclaredRule {
            rule: rule.clone(),
            problem: problem.to_owned(),
        };
        declared.push(declare(&rule, raw).map_err(|problem| invalid(&problem))?);
    }
    let mut checks = Vec::new();
    for (name, check) in file.checks {
        if !is_name(&name) || check.run.trim().is_empty() {
            return Err(ConfigError::InvalidCheck(name));
        }
        let when = check.when.map(|when| when.paths).unwrap_or_default();
        if when.iter().any(|pattern| pattern.trim().is_empty()) {
            return Err(ConfigError::EmptyCheckPattern(name));
        }
        let reuse = match check.reuse.as_deref() {
            None => Reuse::SameFiles,
            Some("paths") if !when.is_empty() => Reuse::SamePaths,
            Some(_) => return Err(ConfigError::InvalidReuse(name)),
        };
        checks.push(CheckCommand {
            name,
            run: check.run,
            when,
            reuse,
        });
    }
    let (prefix, writers, reverify, carry) = match file.records {
        Some(records) => (
            records.prefix.unwrap_or_else(|| PREFIX.to_owned()),
            records.writers,
            records.reverify,
            records.carry,
        ),
        None => (PREFIX.to_owned(), Vec::new(), None, None),
    };
    let carries = match carry.as_deref() {
        None | Some("never") => false,
        Some("same-patch") => true,
        Some(other) => return Err(ConfigError::InvalidCarry(other.to_owned())),
    };
    let builds_on_verdicts = match reverify.as_deref() {
        None | Some("everything") => false,
        Some("since-last-verdict") => true,
        Some(other) => return Err(ConfigError::InvalidReverify(other.to_owned())),
    };
    if !is_name(&prefix) {
        return Err(ConfigError::InvalidPrefix(prefix));
    }
    let forge = file.forge.map(|forge| forge.command);
    if forge
        .as_deref()
        .is_some_and(|command| command.trim().is_empty())
    {
        return Err(ConfigError::InvalidForge);
    }
    let blank = |text: &Option<String>| text.as_deref().is_some_and(|text| text.trim().is_empty());
    let oracle = match file.oracle {
        Some(raw) if raw.name.trim().is_empty() || blank(&raw.model) || blank(&raw.url) => {
            return Err(ConfigError::InvalidOracle);
        }
        Some(raw) => Some(OracleConfig {
            name: raw.name,
            model: raw.model,
            url: raw.url,
        }),
        None => None,
    };
    Ok(Config {
        extends: file.extends,
        levels,
        declared,
        checks,
        prefix,
        writers,
        forge,
        oracle,
        verify: depths(file.verify)?,
        protect: protected(file.protect)?,
        budget: match file.budget {
            Some(raw)
                if raw
                    .failed_first_percent
                    .is_some_and(|percent| percent > 100) =>
            {
                return Err(ConfigError::InvalidBudget(
                    "failed_first_percent is a share of the changes, 100 at most".to_owned(),
                ));
            }
            Some(raw) => Some(Budget {
                failed_first_percent: raw.failed_first_percent,
                to_land_minutes: raw.to_land_minutes,
                check_minutes: raw.check_minutes,
                reverts: raw.reverts,
                red_after_landing: raw.red_after_landing,
                unproven_checks: raw.unproven_checks,
            }),
            None => None,
        },
        land_method: match file.land.as_ref().and_then(|land| land.method.clone()) {
            Some(method) if ["merge", "squash", "rebase"].contains(&method.as_str()) => {
                Some(method)
            }
            Some(method) => return Err(ConfigError::InvalidLandMethod(method)),
            None => None,
        },
        land_message: match file.land.and_then(|land| land.message).as_deref() {
            None => LandMessage::ForgeDefault,
            Some("records") => LandMessage::Records,
            Some("pull-request") => LandMessage::PullRequest,
            Some(other) => return Err(ConfigError::InvalidLandMessage(other.to_owned())),
        },
        builds_on_verdicts,
        carries,
    })
}

pub const PLACEHOLDER: &str =
    "echo 'replace this with the command that runs your tests' >&2; exit 1";

pub fn starter(extends: &[String], checks: &[(String, String)]) -> String {
    let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let presets: Vec<String> = extends.iter().map(|preset| quoted(preset)).collect();
    let mut text = format!("extends = [{}]\n", presets.join(", "));
    for (name, run) in checks {
        text.push_str(&format!("\n[checks.{name}]\nrun = {}\n", quoted(run)));
    }
    text
}

fn severity(level: &str) -> Option<Severity> {
    match level {
        "off" => Some(Severity::Off),
        "warn" => Some(Severity::Warn),
        "error" => Some(Severity::Error),
        _ => None,
    }
}

fn declare(rule: &str, raw: RawRule) -> Result<DeclaredRule, String> {
    let id = RuleId::parse(rule).map_err(|_| "is not named plugin/name".to_owned())?;
    if raw.summary.trim().is_empty() {
        return Err("needs a summary".to_owned());
    }
    let level = raw.level.as_deref().unwrap_or("error");
    let severity =
        severity(level).ok_or_else(|| format!("has the level {level}; use off, warn or error"))?;
    let when = raw.when.map(|when| when.paths).unwrap_or_default();
    if when.iter().any(|pattern| pattern.trim().is_empty()) {
        return Err("has an empty pattern in when.paths".to_owned());
    }
    if raw.run.is_some() && (raw.otherwise.is_some() || raw.about.is_some()) {
        return Err("uses otherwise or about, which belong to ask".to_owned());
    }
    let runs = match (raw.at.as_deref(), raw.run.is_some()) {
        (None, _) => Runs::EveryJudgment,
        (Some("land"), true) => Runs::AtLanding,
        (Some(_), _) => return Err("takes at = \"land\" only, and only with run".to_owned()),
    };
    let demand = match (raw.require, raw.ask, raw.run) {
        (None, None, Some(run)) => {
            if run.trim().is_empty() {
                return Err("runs an empty command".to_owned());
            }
            Demand::Command { run, runs }
        }
        (Some(require), None, None) => {
            if raw.otherwise.is_some() || raw.about.is_some() {
                return Err("uses otherwise or about, which belong to ask".to_owned());
            }
            match (require.heading, require.paths, require.approval) {
                (Some(heading), None, None) if heading.trim().is_empty() => {
                    return Err("requires an empty heading".to_owned());
                }
                (Some(heading), None, None) => Demand::Heading(heading),
                (None, Some(paths), None) if paths.is_empty() => {
                    return Err("requires a change to one of no paths".to_owned());
                }
                (None, Some(paths), None)
                    if paths.iter().any(|pattern| pattern.trim().is_empty()) =>
                {
                    return Err("has an empty pattern in require.paths".to_owned());
                }
                (None, Some(paths), None) => Demand::Paths(paths),
                (None, None, Some(people)) if people.is_empty() => {
                    return Err("requires approval from nobody".to_owned());
                }
                (None, None, Some(people))
                    if people.iter().any(|person| person.trim().is_empty()) =>
                {
                    return Err("has an empty name in require.approval".to_owned());
                }
                (None, None, Some(people)) => Demand::Approval(
                    people
                        .iter()
                        .map(|person| person.trim().to_owned())
                        .collect(),
                ),
                _ => {
                    return Err("requires exactly one of heading, paths and approval".to_owned());
                }
            }
        }
        (None, Some(ask), None) => {
            if ask.trim().is_empty() {
                return Err("asks an empty question".to_owned());
            }
            let about = match raw.about.as_deref() {
                None | Some("description") => Part::Description,
                Some("title") => Part::Title,
                Some("body") => Part::Body,
                Some(other) => {
                    return Err(format!(
                        "asks about {other}; use title, body or description"
                    ));
                }
            };
            let otherwise = raw
                .otherwise
                .unwrap_or_else(|| format!("the answer to \"{ask}\" is no"));
            Demand::Answer {
                ask,
                otherwise,
                about,
            }
        }
        _ => return Err("needs exactly one of require, ask and run".to_owned()),
    };
    Ok(DeclaredRule {
        id,
        summary: raw.summary,
        severity,
        when,
        demand,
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
            "run = \"pnpm vitest run\"\n\n",
            "[checks.screens]\n",
            "run = \"pnpm screens\"\n",
            "when = { paths = [\"ui/**\"] }\n",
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
            [
                CheckCommand {
                    name: "screens".to_owned(),
                    run: "pnpm screens".to_owned(),
                    when: vec!["ui/**".to_owned()],
                    reuse: Reuse::SameFiles,
                },
                CheckCommand {
                    name: "test".to_owned(),
                    run: "pnpm vitest run".to_owned(),
                    when: Vec::new(),
                    reuse: Reuse::SameFiles,
                },
            ]
        );
    }

    #[test]
    fn a_file_declares_rules_of_its_own() {
        let config = parse(concat!(
            "[rule.\"team/migration-needs-plan\"]\n",
            "summary = \"A migration comes with a plan.\"\n",
            "when = { paths = [\"db/migrations/**\"] }\n",
            "require = { heading = \"Migration plan\" }\n\n",
            "[rule.\"team/changelog-with-code\"]\n",
            "summary = \"A change to the code says so in the changelog.\"\n",
            "when = { paths = [\"src/**\"] }\n",
            "require = { paths = [\"CHANGELOG.md\", \"changes/**\"] }\n\n",
            "[rule.\"team/workflows-by-a-person\"]\n",
            "summary = \"A person approves a change to the workflows.\"\n",
            "when = { paths = [\".github/workflows/**\"] }\n",
            "require = { approval = [\" alice\", \"bob \"] }\n\n",
            "[rule.\"team/title-says-what-changes\"]\n",
            "summary = \"The title says what changes.\"\n",
            "level = \"warn\"\n",
            "ask = \"Does this title say what behaviour changes?\"\n",
            "about = \"title\"\n\n",
            "[rule.\"team/merged-compiles\"]\n",
            "summary = \"It compiles merged onto the default branch.\"\n",
            "run = \"scripts/merged-compile\"\n",
        ))
        .unwrap();
        assert_eq!(
            config.declared,
            [
                DeclaredRule {
                    id: RuleId::parse("team/changelog-with-code").unwrap(),
                    summary: "A change to the code says so in the changelog.".to_owned(),
                    severity: Severity::Error,
                    when: vec!["src/**".to_owned()],
                    demand: Demand::Paths(vec!["CHANGELOG.md".to_owned(), "changes/**".to_owned()]),
                },
                DeclaredRule {
                    id: RuleId::parse("team/merged-compiles").unwrap(),
                    summary: "It compiles merged onto the default branch.".to_owned(),
                    severity: Severity::Error,
                    when: Vec::new(),
                    demand: Demand::Command {
                        run: "scripts/merged-compile".to_owned(),
                        runs: Runs::EveryJudgment,
                    },
                },
                DeclaredRule {
                    id: RuleId::parse("team/migration-needs-plan").unwrap(),
                    summary: "A migration comes with a plan.".to_owned(),
                    severity: Severity::Error,
                    when: vec!["db/migrations/**".to_owned()],
                    demand: Demand::Heading("Migration plan".to_owned()),
                },
                DeclaredRule {
                    id: RuleId::parse("team/title-says-what-changes").unwrap(),
                    summary: "The title says what changes.".to_owned(),
                    severity: Severity::Warn,
                    when: Vec::new(),
                    demand: Demand::Answer {
                        ask: "Does this title say what behaviour changes?".to_owned(),
                        otherwise:
                            "the answer to \"Does this title say what behaviour changes?\" is no"
                                .to_owned(),
                        about: Part::Title,
                    },
                },
                DeclaredRule {
                    id: RuleId::parse("team/workflows-by-a-person").unwrap(),
                    summary: "A person approves a change to the workflows.".to_owned(),
                    severity: Severity::Error,
                    when: vec![".github/workflows/**".to_owned()],
                    demand: Demand::Approval(vec!["alice".to_owned(), "bob".to_owned()]),
                },
            ]
        );
    }

    #[test]
    fn a_declared_rule_that_does_not_hold_together_says_why() {
        let cases = [
            (
                "summary = \"S\"\n",
                "needs exactly one of require, ask and run",
            ),
            (
                "summary = \"S\"\nask = \"Q?\"\nrequire = { heading = \"H\" }\n",
                "needs exactly one of require, ask and run",
            ),
            ("summary = \" \"\nask = \"Q?\"\n", "needs a summary"),
            (
                "summary = \"S\"\nask = \"Q?\"\nlevel = \"fatal\"\n",
                "has the level fatal; use off, warn or error",
            ),
            (
                "summary = \"S\"\nask = \"Q?\"\nabout = \"diff\"\n",
                "asks about diff; use title, body or description",
            ),
            (
                "summary = \"S\"\nrequire = { heading = \"H\" }\nabout = \"title\"\n",
                "uses otherwise or about, which belong to ask",
            ),
            (
                "summary = \"S\"\nrequire = { heading = \"\" }\n",
                "requires an empty heading",
            ),
            (
                "summary = \"S\"\nrequire = { paths = [] }\n",
                "requires a change to one of no paths",
            ),
            (
                "summary = \"S\"\nrequire = { paths = [\"docs/**\", \" \"] }\n",
                "has an empty pattern in require.paths",
            ),
            (
                "summary = \"S\"\nrequire = { heading = \"H\", paths = [\"docs/**\"] }\n",
                "requires exactly one of heading, paths and approval",
            ),
            (
                "summary = \"S\"\nrequire = { paths = [\"docs/**\"], approval = [\"alice\"] }\n",
                "requires exactly one of heading, paths and approval",
            ),
            (
                "summary = \"S\"\nrequire = {}\n",
                "requires exactly one of heading, paths and approval",
            ),
            (
                "summary = \"S\"\nrequire = { approval = [] }\n",
                "requires approval from nobody",
            ),
            (
                "summary = \"S\"\nrequire = { approval = [\"alice\", \"\"] }\n",
                "has an empty name in require.approval",
            ),
            (
                "summary = \"S\"\nrun = \"x\"\nask = \"Q?\"\n",
                "needs exactly one of require, ask and run",
            ),
            ("summary = \"S\"\nrun = \" \"\n", "runs an empty command"),
            (
                "summary = \"S\"\nrun = \"x\"\notherwise = \"no\"\n",
                "uses otherwise or about, which belong to ask",
            ),
            (
                "summary = \"S\"\nask = \"Q?\"\nwhen = { paths = [\"\"] }\n",
                "has an empty pattern in when.paths",
            ),
        ];
        for (table, problem) in cases {
            assert_eq!(
                parse(&format!("[rule.\"team/x\"]\n{table}")).unwrap_err(),
                ConfigError::InvalidDeclaredRule {
                    rule: "team/x".to_owned(),
                    problem: problem.to_owned()
                },
                "{table}"
            );
        }
        assert_eq!(
            parse("[rule.plan]\nsummary = \"S\"\nask = \"Q?\"\n").unwrap_err(),
            ConfigError::InvalidDeclaredRule {
                rule: "plan".to_owned(),
                problem: "is not named plugin/name".to_owned()
            }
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
    fn a_starter_file_reads_back_as_what_it_was_made_from() {
        let extends = [
            "mergelint/recommended".to_owned(),
            "pstack/recommended".to_owned(),
        ];
        let checks = [
            ("test".to_owned(), "cargo test --workspace".to_owned()),
            (
                "quotes".to_owned(),
                "sh -c \"echo 'it''s \\\"quoted\\\"'\"".to_owned(),
            ),
            ("placeholder".to_owned(), PLACEHOLDER.to_owned()),
        ];
        let text = starter(&extends, &checks);
        assert!(text.starts_with(
            "extends = [\"mergelint/recommended\", \"pstack/recommended\"]\n\n[checks.test]\nrun = \"cargo test --workspace\"\n"
        ));
        let config = parse(&text).unwrap();
        assert_eq!(config.extends, extends);
        let read: Vec<(String, String)> = config
            .checks
            .into_iter()
            .map(|check| (check.name, check.run))
            .collect();
        let mut expected = checks.to_vec();
        expected.sort();
        assert_eq!(read, expected);
    }

    #[test]
    fn the_file_may_name_an_oracle_and_never_holds_its_key() {
        assert_eq!(parse("").unwrap().oracle, None);
        let named = parse("[oracle]\nuse = \"jev\"\n").unwrap().oracle.unwrap();
        assert_eq!(
            (named.name.as_str(), named.model, named.url),
            ("jev", None, None)
        );
        let pinned = parse(
            "[oracle]\nuse = \"jev\"\nmodel = \"jev-1.14.0\"\nurl = \"http://127.0.0.1:9/v1/systemone\"\n",
        )
        .unwrap()
        .oracle
        .unwrap();
        assert_eq!(pinned.model.as_deref(), Some("jev-1.14.0"));
        assert_eq!(
            pinned.url.as_deref(),
            Some("http://127.0.0.1:9/v1/systemone")
        );
        for refused in [
            "[oracle]\nuse = \"\"\n",
            "[oracle]\nuse = \"jev\"\nmodel = \" \"\n",
        ] {
            assert_eq!(parse(refused).unwrap_err(), ConfigError::InvalidOracle);
        }
        assert!(matches!(
            parse("[oracle]\nuse = \"jev\"\nkey = \"secret\"\n").unwrap_err(),
            ConfigError::Syntax(_)
        ));
    }

    #[test]
    fn the_file_may_name_a_command_to_be_the_forge() {
        assert_eq!(parse("").unwrap().forge, None);
        let config =
            parse("[forge]\ncommand = \"mergelint-gitlab --host example.test\"\n").unwrap();
        assert_eq!(
            config.forge.as_deref(),
            Some("mergelint-gitlab --host example.test")
        );
        assert_eq!(
            parse("[forge]\ncommand = \" \"\n").unwrap_err(),
            ConfigError::InvalidForge
        );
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
        assert_eq!(
            parse("[checks.test]\nrun = \"x\"\nwhen = { paths = [\" \"] }\n")
                .unwrap_err()
                .to_string(),
            "[checks.test] has an empty pattern in when.paths"
        );
        assert_eq!(
            parse("[checks.e2e]\nrun = \"x\"\nwhen = { paths = [\"ui/**\"] }\nreuse = \"paths\"\n")
                .unwrap()
                .checks[0]
                .reuse,
            Reuse::SamePaths
        );
        let at_land = parse(
            "[rule.\"team/merged\"]\nsummary = \"S\"\nrun = \"scripts/merged\"\nat = \"land\"\n",
        )
        .unwrap();
        assert_eq!(
            at_land.declared[0].demand,
            Demand::Command {
                run: "scripts/merged".to_owned(),
                runs: Runs::AtLanding,
            }
        );
        for wrong in [
            "[rule.\"team/x\"]\nsummary = \"S\"\nask = \"Q?\"\nat = \"land\"\n",
            "[rule.\"team/x\"]\nsummary = \"S\"\nrun = \"x\"\nat = \"merge\"\n",
        ] {
            assert!(
                parse(wrong)
                    .unwrap_err()
                    .to_string()
                    .ends_with("takes at = \"land\" only, and only with run"),
                "{wrong}"
            );
        }
        for wrong in [
            "[checks.e2e]\nrun = \"x\"\nreuse = \"paths\"\n",
            "[checks.e2e]\nrun = \"x\"\nwhen = { paths = [\"ui/**\"] }\nreuse = \"files\"\n",
        ] {
            assert_eq!(
                parse(wrong).unwrap_err().to_string(),
                "[checks.e2e] takes reuse = \"paths\" only, and only with when.paths"
            );
        }
        for syntax in [
            "extend = []\n",
            "[checks.test]\nrun = \"x\"\nshell = true\n",
        ] {
            assert!(matches!(parse(syntax).unwrap_err(), ConfigError::Syntax(_)));
        }
    }
    #[test]
    fn a_verdict_builds_on_an_earlier_one_only_where_the_file_says_so() {
        assert!(!parse("").unwrap().builds_on_verdicts);
        assert!(
            !parse("[records]\nreverify = \"everything\"\n")
                .unwrap()
                .builds_on_verdicts
        );
        assert!(
            parse("[records]\nreverify = \"since-last-verdict\"\n")
                .unwrap()
                .builds_on_verdicts
        );
        assert_eq!(
            parse("[records]\nreverify = \"never\"\n")
                .unwrap_err()
                .to_string(),
            "[records] gives reverify = \"never\"; use everything or since-last-verdict"
        );
    }

    #[test]
    fn a_verdict_carries_across_a_rebase_only_where_the_file_says_so() {
        assert!(!parse("").unwrap().carries);
        assert!(!parse("[records]\ncarry = \"never\"\n").unwrap().carries);
        assert!(
            parse("[records]\ncarry = \"same-patch\"\n")
                .unwrap()
                .carries
        );
        assert_eq!(
            parse("[records]\ncarry = \"always\"\n")
                .unwrap_err()
                .to_string(),
            "[records] gives carry = \"always\"; use never or same-patch"
        );
    }

    #[test]
    fn a_budget_says_how_much_the_last_changes_may_spend() {
        assert_eq!(parse("").unwrap().budget, None);
        assert_eq!(
            parse("[budget]\nfailed_first_percent = 40\nto_land_minutes = 120\nreverts = 1\n")
                .unwrap()
                .budget,
            Some(Budget {
                failed_first_percent: Some(40),
                to_land_minutes: Some(120),
                reverts: Some(1),
                ..Budget::default()
            })
        );
        assert_eq!(
            parse("[budget]\nfailed_first_percent = 140\n")
                .unwrap_err()
                .to_string(),
            "[budget]: failed_first_percent is a share of the changes, 100 at most"
        );
        assert!(matches!(
            parse("[budget]\nmerges = 3\n").unwrap_err(),
            ConfigError::Syntax(_)
        ));
    }

    #[test]
    fn mergelint_toml_is_always_protected_and_a_file_may_protect_more() {
        assert_eq!(parse("").unwrap().protect, ["mergelint.toml"]);
        assert_eq!(
            parse("protect = [\".github/workflows/**\", \"mergelint.toml\", \"CODEOWNERS\"]\n")
                .unwrap()
                .protect,
            ["mergelint.toml", ".github/workflows/**", "CODEOWNERS"]
        );
        assert_eq!(
            parse("protect = [\" \"]\n").unwrap_err().to_string(),
            "protect has an empty pattern"
        );
    }

    #[test]
    fn the_file_may_say_how_a_pull_request_is_merged_when_it_lands() {
        assert_eq!(parse("").unwrap().land_method, None);
        assert_eq!(parse("[land]\n").unwrap().land_method, None);
        for method in ["merge", "squash", "rebase"] {
            let config = parse(&format!("[land]\nmethod = \"{method}\"\n")).unwrap();
            assert_eq!(config.land_method.as_deref(), Some(method));
        }
        assert_eq!(
            parse("[land]\nmethod = \"fast-forward\"\n")
                .unwrap_err()
                .to_string(),
            "[land] gives method = \"fast-forward\"; use merge, squash or rebase"
        );
        assert_eq!(parse("").unwrap().land_message, LandMessage::ForgeDefault);
        for (said, message) in [
            ("records", LandMessage::Records),
            ("pull-request", LandMessage::PullRequest),
        ] {
            let config = parse(&format!("[land]\nmessage = \"{said}\"\n")).unwrap();
            assert_eq!(config.land_message, message);
        }
        assert_eq!(
            parse("[land]\nmessage = \"description\"\n")
                .unwrap_err()
                .to_string(),
            "[land] gives message = \"description\"; use records or pull-request"
        );
    }

    #[test]
    fn the_file_may_say_how_deep_each_kind_of_change_is_to_be_verified() {
        let config = parse(concat!(
            "[[verify]]\nname = \"none\"\nonly = [\"**/*.lock\"]\n\n",
            "[[verify]]\nname = \"light\"\nonly = [\"docs/**\", \"**/*.md\"]\nask = \" Read the diff. \"\n\n",
            "[[verify]]\nname = \"full\"\n",
        ))
        .unwrap();
        assert_eq!(
            config.verify,
            [
                Depth {
                    name: "none".to_owned(),
                    only: vec!["**/*.lock".to_owned()],
                    ask: None
                },
                Depth {
                    name: "light".to_owned(),
                    only: vec!["docs/**".to_owned(), "**/*.md".to_owned()],
                    ask: Some("Read the diff.".to_owned())
                },
                Depth {
                    name: "full".to_owned(),
                    only: Vec::new(),
                    ask: None
                },
            ]
        );
        assert_eq!(parse("").unwrap().verify, []);
    }

    #[test]
    fn a_depth_that_could_never_apply_or_does_not_hold_together_says_why() {
        let light = "[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\n";
        let cases = [
            (
                "[[verify]]\nname = \"Light\"\n".to_owned(),
                "[[verify]] the depth \"Light\" is not named in lowercase words joined by hyphens",
            ),
            (
                format!("{light}{light}"),
                "[[verify]] the depth \"light\" is given twice",
            ),
            (
                "[[verify]]\nname = \"light\"\nonly = []\n".to_owned(),
                "[[verify]] the depth \"light\" has an empty only; leave only out for the depth every other change gets",
            ),
            (
                "[[verify]]\nname = \"light\"\nonly = [\" \"]\n".to_owned(),
                "[[verify]] the depth \"light\" has an empty pattern in only",
            ),
            (
                format!("[[verify]]\nname = \"full\"\n{light}"),
                "[[verify]] the depth \"full\" has no only, so it takes every change and the depths after it can never apply; put it last",
            ),
            (
                format!("{light}[[verify]]\nname = \"none\"\nonly = [\"**/*.lock\"]\n"),
                "[[verify]] the depth \"none\" asks for no verdict, which is the lightest there is; put it first",
            ),
            (
                "[[verify]]\nname = \"none\"\n".to_owned(),
                "[[verify]] the depth \"none\" asks for no verdict and has no only, so no change would ever need one; give it an only, or turn mergelint/verdict-covers-head off",
            ),
            (
                "[[verify]]\nname = \"none\"\nonly = [\"**/*.lock\"]\nask = \"Look.\"\n".to_owned(),
                "[[verify]] the depth \"none\" asks for no verdict, so it has nothing to ask",
            ),
            (
                "[[verify]]\nname = \"light\"\nask = \"\"\"\nOne.\nTwo.\"\"\"\n".to_owned(),
                "[[verify]] the depth \"light\" needs an ask of one line, or none",
            ),
            (
                "[[verify]]\nname = \"light\"\nask = \" \"\n".to_owned(),
                "[[verify]] the depth \"light\" needs an ask of one line, or none",
            ),
        ];
        for (text, problem) in cases {
            assert_eq!(parse(&text).unwrap_err().to_string(), problem, "{text}");
        }
        assert!(matches!(
            parse("[[verify]]\nname = \"light\"\nany = [\"x\"]\n").unwrap_err(),
            ConfigError::Syntax(_)
        ));
    }
}
