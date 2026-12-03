mod glob;
mod next;

pub use next::{Next, next};

use mergelint_model::{
    Actor, Answer, Answers, Change, DeclaredRule, Delta, Demand, Depth, Finding, Found, Leeway,
    Level, Options, Part, Question, Record, RecordKind, RuleId, Runs, Scope, Setting, SettingKind,
    Severity, Sha, Since, Verdict, Wanted, is_name, names,
};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;

pub type Check = fn(&Change, &Options, &Wanted) -> Vec<Found>;
pub type State = fn(&Change) -> String;

#[derive(Debug, Clone, Copy)]
pub struct Asked {
    pub ask: &'static str,
    pub otherwise: &'static str,
    pub action: Option<&'static str>,
    pub state: State,
}

#[derive(Debug, Clone, Copy)]
pub enum Judgment {
    Facts(Check),
    Answer(Asked),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    Behind,
    Lines,
    Loosening,
}

#[derive(Debug, Clone)]
pub struct RuleDefinition {
    pub name: &'static str,
    pub summary: &'static str,
    pub options: &'static [(&'static str, Leeway)],
    pub reads: &'static [Fact],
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
enum Judge {
    Facts(Check),
    Answer {
        ask: String,
        otherwise: String,
        action: Option<String>,
        state: State,
    },
    Heading(String),
    Paths(Vec<String>),
    Approval(Vec<String>),
    Command {
        run: String,
        runs: Runs,
    },
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub id: RuleId,
    pub summary: String,
    pub options: &'static [(&'static str, Leeway)],
    reads: &'static [Fact],
    when: Vec<String>,
    judge: Judge,
}

impl Rule {
    pub fn asks(&self) -> bool {
        matches!(self.judge, Judge::Answer { .. })
    }

    fn applies(&self, change: &Change) -> bool {
        touches(&self.when, &change.paths)
    }
}

pub fn touches(when: &[String], paths: &[String]) -> bool {
    when.is_empty() || touches_one_of(when, paths)
}

pub fn approved(change: &Change, people: &[&str]) -> bool {
    change.proposed.approvals.iter().any(|approval| {
        approval.at == change.head
            && people
                .iter()
                .any(|person| person.eq_ignore_ascii_case(&approval.by))
    })
}

pub fn either(people: &[&str]) -> String {
    match people {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => people.join(""),
    }
}

fn touches_one_of(patterns: &[String], paths: &[String]) -> bool {
    paths
        .iter()
        .any(|path| patterns.iter().any(|pattern| glob::matches(pattern, path)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    InvalidName(String),
    DuplicateRule(RuleId),
    DuplicatePreset(String),
    PluginsName(RuleId),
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
            Self::DuplicateRule(id) => write!(formatter, "the rule {id} is defined twice"),
            Self::DuplicatePreset(name) => {
                write!(formatter, "two plugins define the preset {name}")
            }
            Self::PluginsName(id) => write!(
                formatter,
                "the rule {id} is declared under the name of an installed plugin; use a name of your own, such as team/{}",
                id.name()
            ),
            Self::UnknownPreset(name) => write!(formatter, "no plugin defines the preset {name}"),
            Self::UnknownRule(id) => write!(formatter, "nothing defines the rule {id}"),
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
    plugins: BTreeSet<&'static str>,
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
        self.plugins.insert(plugin.name);
        for definition in plugin.rules {
            let id = RuleId::new(plugin.name, definition.name)
                .map_err(|invalid| RegistryError::InvalidName(invalid.0))?;
            let judge = match definition.judgment {
                Judgment::Facts(check) => Judge::Facts(check),
                Judgment::Answer(asked) => Judge::Answer {
                    ask: asked.ask.to_owned(),
                    otherwise: asked.otherwise.to_owned(),
                    action: asked.action.map(str::to_owned),
                    state: asked.state,
                },
            };
            self.insert(Rule {
                id,
                summary: definition.summary.to_owned(),
                options: definition.options,
                reads: definition.reads,
                when: Vec::new(),
                judge,
            })?;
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

    pub fn declare(&mut self, declared: &DeclaredRule) -> Result<(), RegistryError> {
        if self.plugins.contains(declared.id.plugin()) {
            return Err(RegistryError::PluginsName(declared.id.clone()));
        }
        let judge = match &declared.demand {
            Demand::Heading(heading) => Judge::Heading(heading.clone()),
            Demand::Paths(paths) => Judge::Paths(paths.clone()),
            Demand::Approval(people) => Judge::Approval(people.clone()),
            Demand::Command { run, runs } => Judge::Command {
                run: run.clone(),
                runs: *runs,
            },
            Demand::Answer {
                ask,
                otherwise,
                about,
            } => Judge::Answer {
                ask: ask.clone(),
                otherwise: otherwise.clone(),
                action: None,
                state: match about {
                    Part::Title => title,
                    Part::Body => body,
                    Part::Description => Change::description,
                },
            },
        };
        self.insert(Rule {
            id: declared.id.clone(),
            summary: declared.summary.clone(),
            options: &[],
            reads: &[],
            when: declared.when.clone(),
            judge,
        })
    }

    fn insert(&mut self, rule: Rule) -> Result<(), RegistryError> {
        let id = rule.id.clone();
        match self.rules.insert(id.clone(), rule) {
            Some(_) => Err(RegistryError::DuplicateRule(id)),
            None => Ok(()),
        }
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
                let Some((_, leeway)) = declared else {
                    return Err(RegistryError::UnknownOption {
                        rule: rule.id.clone(),
                        option: option.clone(),
                    });
                };
                if setting.kind() != leeway.kind() {
                    return Err(RegistryError::WrongOption {
                        rule: rule.id.clone(),
                        option: option.clone(),
                        wants: leeway.kind(),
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
            .map(|(rule, severity, options)| (rule.clone(), severity, filled(rule, options)))
            .collect();
        Ok(Ruleset {
            rules,
            depths: Vec::new(),
            protected: Vec::new(),
            checks: Vec::new(),
            builds_on_verdicts: false,
            carries: false,
        })
    }

    fn known(&self, text: &str) -> Result<&Rule, RegistryError> {
        RuleId::parse(text)
            .ok()
            .and_then(|id| self.rules.get(&id))
            .ok_or_else(|| RegistryError::UnknownRule(text.to_owned()))
    }
}

fn filled(rule: &Rule, mut options: Options) -> Options {
    for (name, leeway) in rule.options {
        let settled = match options.get(*name) {
            Some(Setting::Text(text)) if names(text).is_empty() => leeway.unset(),
            Some(given) => leeway.settled(given),
            None => leeway.unset(),
        };
        options.insert((*name).to_owned(), settled);
    }
    options
}

fn title(change: &Change) -> String {
    change.title.clone()
}

fn body(change: &Change) -> String {
    change.body.clone()
}

fn has_heading(text: &str, heading: &str) -> bool {
    text.lines().any(|line| {
        let name = line.trim_start_matches('#');
        name.len() < line.len() && name.trim() == heading
    })
}

pub fn wanted(depths: &[Depth], protected: &[String], paths: &[String]) -> Wanted {
    let guarded = paths
        .iter()
        .any(|path| protected.iter().any(|pattern| glob::matches(pattern, path)));
    let takes = |depth: &Depth, path: &str| {
        depth.only.is_empty()
            || depth
                .only
                .iter()
                .any(|pattern| glob::matches(pattern, path))
    };
    let deepest = if guarded || paths.is_empty() {
        depths.iter().position(|depth| depth.only.is_empty())
    } else {
        paths
            .iter()
            .map(|path| depths.iter().position(|depth| takes(depth, path)))
            .collect::<Option<Vec<usize>>>()
            .and_then(|found| found.into_iter().max())
    };
    match deepest {
        Some(found) => Wanted::at(
            &depths[found],
            depths[found..]
                .iter()
                .map(|depth| depth.name.clone())
                .collect(),
        ),
        None => Wanted::everything(),
    }
}

pub fn wanted_since(
    depths: &[Depth],
    protected: &[String],
    paths: &[String],
    delta: Option<&Delta>,
    builds_on_verdicts: bool,
) -> Wanted {
    let mut whole = wanted(depths, protected, paths);
    whole.builds_on_verdicts = builds_on_verdicts;
    whole.since = delta.map(|delta| {
        let part = wanted(depths, protected, &delta.paths);
        Since {
            after: delta.after.clone(),
            commits: delta.commits,
            depth: part.depth,
            ask: part.ask,
        }
    });
    whole
}

#[derive(Debug, Clone, Default)]
pub struct Ruleset {
    rules: Vec<(Rule, Severity, Options)>,
    depths: Vec<Depth>,
    protected: Vec<String>,
    checks: Vec<(String, Vec<String>)>,
    builds_on_verdicts: bool,
    carries: bool,
}

impl Ruleset {
    pub fn verified_at(mut self, depths: Vec<Depth>) -> Self {
        self.depths = depths;
        self
    }

    pub fn protecting(mut self, protected: Vec<String>) -> Self {
        self.protected = protected;
        self
    }

    pub fn carrying(mut self, carries: bool) -> Self {
        self.carries = carries;
        self
    }

    pub fn checked_by(mut self, checks: Vec<(String, Vec<String>)>) -> Self {
        self.checks = checks;
        self
    }

    pub fn as_judged(&self, change: &Change) -> Change {
        if self.carries {
            change.clone().carrying()
        } else {
            change.clone()
        }
    }

    pub fn building_on_verdicts(mut self, builds: bool) -> Self {
        self.builds_on_verdicts = builds;
        self
    }

    pub fn builds_on_verdicts(&self) -> bool {
        self.builds_on_verdicts
    }

    pub fn wanted(&self, change: &Change, delta: Option<&Delta>) -> Wanted {
        let mut wanted = wanted_since(
            &self.depths,
            &self.protected,
            &change.paths,
            delta.filter(|_| self.builds_on_verdicts),
            self.builds_on_verdicts,
        );
        wanted.checks = self
            .checks
            .iter()
            .filter(|(_, when)| touches(when, &change.paths))
            .map(|(name, _)| name.clone())
            .collect();
        wanted
    }

    pub fn levels(&self) -> impl Iterator<Item = (&Rule, Severity, &Options)> {
        self.rules
            .iter()
            .map(|(rule, severity, options)| (rule, *severity, options))
    }

    pub fn rules(&self) -> impl Iterator<Item = (&Rule, Severity)> {
        self.rules
            .iter()
            .map(|(rule, severity, _)| (rule, *severity))
    }

    pub fn reads(&self, fact: Fact, change: &Change) -> bool {
        self.rules
            .iter()
            .any(|(rule, _, _)| rule.applies(change) && rule.reads.contains(&fact))
    }

    pub fn reading(&self, fact: Fact) -> Vec<RuleId> {
        self.rules
            .iter()
            .filter(|(rule, _, _)| rule.reads.contains(&fact))
            .map(|(rule, _, _)| rule.id.clone())
            .collect()
    }

    pub fn left_for_landing(&self) -> Vec<RuleId> {
        self.rules
            .iter()
            .filter(|(rule, _, _)| {
                matches!(
                    rule.judge,
                    Judge::Command {
                        runs: Runs::AtLanding,
                        ..
                    }
                )
            })
            .map(|(rule, _, _)| rule.id.clone())
            .collect()
    }

    pub fn questions(&self, change: &Change) -> Vec<Question> {
        self.rules
            .iter()
            .filter(|(rule, _, _)| rule.applies(change))
            .filter_map(|(rule, _, _)| match &rule.judge {
                Judge::Answer { ask, state, .. } => Some(Question {
                    rule: rule.id.clone(),
                    ask: ask.clone(),
                    state: state(change),
                }),
                Judge::Facts(_)
                | Judge::Heading(_)
                | Judge::Paths(_)
                | Judge::Approval(_)
                | Judge::Command { .. } => None,
            })
            .collect()
    }

    pub fn commands(&self, change: &Change) -> Vec<(RuleId, String, Runs)> {
        self.rules
            .iter()
            .filter(|(rule, _, _)| rule.applies(change))
            .filter_map(|(rule, _, _)| match &rule.judge {
                Judge::Command { run, runs } => Some((rule.id.clone(), run.clone(), *runs)),
                Judge::Facts(_)
                | Judge::Heading(_)
                | Judge::Paths(_)
                | Judge::Approval(_)
                | Judge::Answer { .. } => None,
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
    evaluate_since(change, None, ruleset, answers)
}

pub fn worth_building_on(change: &Change, delta: &Delta, ruleset: &Ruleset) -> bool {
    let stopped_by = |depth: Option<String>, after: Option<Sha>| -> BTreeSet<RuleId> {
        let mut supposed = change.clone();
        supposed.records.push(Record {
            kind: RecordKind::Verdict(Verdict::Pass),
            sha: change.head.clone(),
            by: Actor::Agent(String::new()),
            account: Actor::Person(String::new()),
            comment: None,
            written: None,
            scope: Scope {
                depth,
                after,
                ..Scope::default()
            },
            fields: Default::default(),
        });
        evaluate(&supposed, ruleset, &Answers::new())
            .findings
            .into_iter()
            .filter(|finding| finding.severity == Severity::Error)
            .map(|finding| finding.rule)
            .collect()
    };
    let about_the_whole = stopped_by(
        wanted(&ruleset.depths, &ruleset.protected, &change.paths).depth,
        None,
    );
    let about_what_changed = wanted(&ruleset.depths, &ruleset.protected, &delta.paths).depth;
    stopped_by(about_what_changed, Some(delta.after.clone())).is_subset(&about_the_whole)
}

pub fn evaluate_since(
    change: &Change,
    delta: Option<&Delta>,
    ruleset: &Ruleset,
    answers: &Answers,
) -> Report {
    let change = &ruleset.as_judged(change);
    let wanted = ruleset.wanted(change, delta);
    let mut findings = Vec::new();
    for (rule, severity, options) in &ruleset.rules {
        if !rule.applies(change) {
            continue;
        }
        let found = match &rule.judge {
            Judge::Facts(check) => check(change, options, &wanted)
                .into_iter()
                .map(|found| (*severity, found))
                .collect(),
            Judge::Heading(heading) if has_heading(&change.body, heading) => Vec::new(),
            Judge::Heading(heading) => vec![(
                *severity,
                Found::author(
                    format!("the description has no heading \"{heading}\""),
                    &format!(
                        "add the heading \"{heading}\" to the description and write what it asks for"
                    ),
                ),
            )],
            Judge::Paths(alongside) if touches_one_of(alongside, &change.paths) => Vec::new(),
            Judge::Paths(alongside) => vec![(
                *severity,
                Found::author(
                    format!("the change touches none of {}", alongside.join(", ")),
                    &format!(
                        "change one of {} as this rule asks, and push",
                        alongside.join(", ")
                    ),
                ),
            )],
            Judge::Approval(people) => {
                let people: Vec<&str> = people.iter().map(String::as_str).collect();
                if approved(change, &people) {
                    Vec::new()
                } else {
                    vec![(
                        *severity,
                        Found::nobody(format!(
                            "{} keeps the change for a person to decide: mergelint lands it only once {} approves it on the forge at {}, and otherwise a person merges it there",
                            rule.id,
                            either(&people),
                            change.head
                        )),
                    )]
                }
            }
            Judge::Command { run: command, .. } => match answers.get(&rule.id) {
                Some(Ok(Answer::Found(found))) => found
                    .iter()
                    .cloned()
                    .map(|found| (*severity, found))
                    .collect(),
                Some(Err(reason)) => vec![(
                    *severity,
                    Found::nobody(format!("`{command}` could not judge this change: {reason}")),
                )],
                Some(Ok(Answer::LeftForLanding)) => vec![(
                    Severity::Warn,
                    Found::nobody(format!(
                        "not judged here: `{command}` runs only in `mergelint land` and `mergelint can-merge --at land`"
                    )),
                )],
                Some(Ok(Answer::Likelihood(_))) | None => vec![(
                    *severity,
                    Found::nobody(format!("`{command}` was not run for this change")),
                )],
            },
            Judge::Answer {
                ask,
                otherwise,
                action,
                ..
            } => match answers.get(&rule.id) {
                Some(Ok(Answer::Likelihood(likelihood))) if likelihood.holds() => Vec::new(),
                Some(Ok(Answer::Likelihood(likelihood))) if likelihood.fails() => vec![(
                    *severity,
                    Found::author(
                        otherwise.clone(),
                        &action.clone().unwrap_or_else(|| {
                            format!("change the description so that the answer to \"{ask}\" is yes")
                        }),
                    ),
                )],
                Some(Ok(Answer::Likelihood(likelihood))) => vec![(
                    Severity::Warn,
                    Found::nobody(format!(
                        "the answer to \"{ask}\" was unsure, at {likelihood}"
                    )),
                )],
                Some(Err(reason)) => vec![(
                    Severity::Warn,
                    Found::nobody(format!("not judged: {reason}")),
                )],
                Some(Ok(Answer::Found(_) | Answer::LeftForLanding)) | None => vec![(
                    Severity::Warn,
                    Found::nobody(format!("not judged: no oracle answered \"{ask}\"")),
                )],
            },
        };
        for (severity, found) in found {
            findings.push(Finding {
                rule: rule.id.clone(),
                severity,
                message: found.message,
                owed_by: found.owed_by,
                action: found.action,
                held_by: found.held_by,
                last: found.last,
            });
        }
    }
    Report { findings }
}
