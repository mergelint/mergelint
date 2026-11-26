use mergelint_model::{
    Answers, Change, Finding, Level, Options, Question, RuleId, SettingKind, Severity, is_name,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

pub type Check = fn(&Change, &Options) -> Vec<String>;

#[derive(Debug, Clone, Copy)]
pub struct Asked {
    pub ask: &'static str,
    pub otherwise: &'static str,
    pub state: fn(&Change) -> String,
}

#[derive(Debug, Clone, Copy)]
pub enum Judgment {
    Facts(Check),
    Answer(Asked),
}

#[derive(Debug, Clone)]
pub struct RuleDefinition {
    pub name: &'static str,
    pub summary: &'static str,
    pub options: &'static [(&'static str, SettingKind)],
    pub judgment: Judgment,
}

#[derive(Debug, Clone)]
pub struct PresetDefinition {
    pub name: &'static str,
    pub levels: &'static [(&'static str, Severity)],
}

#[derive(Debug, Clone)]
pub struct Plugin {
    pub name: &'static str,
    pub rules: Vec<RuleDefinition>,
    pub presets: Vec<PresetDefinition>,
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub id: RuleId,
    pub summary: &'static str,
    pub options: &'static [(&'static str, SettingKind)],
    pub judgment: Judgment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    InvalidName(String),
    DuplicateRule(RuleId),
    DuplicatePreset(String),
    UnknownPreset(String),
    UnknownRule(String),
    UnknownOption {
        rule: RuleId,
        option: String,
    },
    WrongOption {
        rule: RuleId,
        option: String,
        wants: SettingKind,
    },
}

impl fmt::Display for RegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(name) => {
                write!(formatter, "not lowercase words joined by hyphens: {name}")
            }
            Self::DuplicateRule(id) => write!(formatter, "two plugins define the rule {id}"),
            Self::DuplicatePreset(name) => {
                write!(formatter, "two plugins define the preset {name}")
            }
            Self::UnknownPreset(name) => write!(formatter, "no plugin defines the preset {name}"),
            Self::UnknownRule(id) => write!(formatter, "no plugin defines the rule {id}"),
            Self::UnknownOption { rule, option } => {
                write!(formatter, "the rule {rule} has no option {option}")
            }
            Self::WrongOption {
                rule,
                option,
                wants,
            } => write!(
                formatter,
                "the option {option} of the rule {rule} takes {wants}"
            ),
        }
    }
}

impl Error for RegistryError {}

#[derive(Debug, Clone, Default)]
pub struct Registry {
    rules: BTreeMap<RuleId, Rule>,
    presets: BTreeMap<String, &'static [(&'static str, Severity)]>,
}

impl Registry {
    pub fn with(plugins: impl IntoIterator<Item = Plugin>) -> Result<Self, RegistryError> {
        let mut registry = Self::default();
        for plugin in plugins {
            registry.add(plugin)?;
        }
        Ok(registry)
    }

    pub fn add(&mut self, plugin: Plugin) -> Result<(), RegistryError> {
        for definition in plugin.rules {
            let id = RuleId::new(plugin.name, definition.name)
                .map_err(|invalid| RegistryError::InvalidName(invalid.0))?;
            let rule = Rule {
                id: id.clone(),
                summary: definition.summary,
                options: definition.options,
                judgment: definition.judgment,
            };
            if self.rules.insert(id.clone(), rule).is_some() {
                return Err(RegistryError::DuplicateRule(id));
            }
        }
        for preset in plugin.presets {
            let name = format!("{}/{}", plugin.name, preset.name);
            if !is_name(plugin.name) || !is_name(preset.name) {
                return Err(RegistryError::InvalidName(name));
            }
            if self.presets.insert(name.clone(), preset.levels).is_some() {
                return Err(RegistryError::DuplicatePreset(name));
            }
        }
        Ok(())
    }

    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        self.rules.values()
    }

    pub fn presets(&self) -> impl Iterator<Item = &str> {
        self.presets.keys().map(String::as_str)
    }

    pub fn ruleset(&self, extends: &[String], levels: &[Level]) -> Result<Ruleset, RegistryError> {
        let mut chosen = BTreeMap::new();
        for name in extends {
            let preset = self
                .presets
                .get(name)
                .ok_or_else(|| RegistryError::UnknownPreset(name.clone()))?;
            for (text, severity) in *preset {
                let rule = self.known(text)?;
                chosen.insert(rule.id.clone(), (rule, *severity, Options::new()));
            }
        }
        for level in levels {
            let rule = self.known(&level.rule.to_string())?;
            for (option, setting) in &level.options {
                let declared = rule.options.iter().find(|(name, _)| name == option);
                let Some((_, wants)) = declared else {
                    return Err(RegistryError::UnknownOption {
                        rule: rule.id.clone(),
                        option: option.clone(),
                    });
                };
                if setting.kind() != *wants {
                    return Err(RegistryError::WrongOption {
                        rule: rule.id.clone(),
                        option: option.clone(),
                        wants: *wants,
                    });
                }
            }
            chosen.insert(
                rule.id.clone(),
                (rule, level.severity, level.options.clone()),
            );
        }
        let rules = chosen
            .into_values()
            .filter(|(_, severity, _)| *severity != Severity::Off)
            .map(|(rule, severity, options)| (rule.clone(), severity, options))
            .collect();
        Ok(Ruleset { rules })
    }

    fn known(&self, text: &str) -> Result<&Rule, RegistryError> {
        RuleId::parse(text)
            .ok()
            .and_then(|id| self.rules.get(&id))
            .ok_or_else(|| RegistryError::UnknownRule(text.to_owned()))
    }
}

#[derive(Debug, Clone, Default)]
pub struct Ruleset {
    rules: Vec<(Rule, Severity, Options)>,
}

impl Ruleset {
    pub fn rules(&self) -> impl Iterator<Item = (&Rule, Severity)> {
        self.rules
            .iter()
            .map(|(rule, severity, _)| (rule, *severity))
    }

    pub fn questions(&self, change: &Change) -> Vec<Question> {
        self.rules
            .iter()
            .filter_map(|(rule, _, _)| match rule.judgment {
                Judgment::Answer(asked) => Some(Question {
                    rule: rule.id.clone(),
                    ask: asked.ask.to_owned(),
                    state: (asked.state)(change),
                }),
                Judgment::Facts(_) => None,
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
}

impl Report {
    pub fn blocked(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.severity == Severity::Error)
    }
}

pub fn evaluate(change: &Change, ruleset: &Ruleset, answers: &Answers) -> Report {
    let mut findings = Vec::new();
    for (rule, severity, options) in &ruleset.rules {
        let found = match rule.judgment {
            Judgment::Facts(check) => check(change, options)
                .into_iter()
                .map(|message| (*severity, message))
                .collect(),
            Judgment::Answer(asked) => match answers.get(&rule.id) {
                Some(likelihood) if likelihood.holds() => Vec::new(),
                Some(likelihood) if likelihood.fails() => {
                    vec![(*severity, asked.otherwise.to_owned())]
                }
                Some(likelihood) => vec![(
                    Severity::Warn,
                    format!(
                        "the answer to \"{}\" was unsure, at {likelihood}",
                        asked.ask
                    ),
                )],
                None => vec![(
                    Severity::Warn,
                    format!("not judged: no oracle answered \"{}\"", asked.ask),
                )],
            },
        };
        for (severity, message) in found {
            findings.push(Finding {
                rule: rule.id.clone(),
                severity,
                message,
            });
        }
    }
    Report { findings }
}
