use mergelint_config::{CheckCommand, Config, Reuse};
use mergelint_engine::Registry;
use mergelint_model::{Leeway, Options, RuleId, Setting, Severity, names};
use std::collections::BTreeMap;

fn added<'a>(then: &[String], now: &'a [String]) -> Vec<&'a str> {
    now.iter()
        .filter(|pattern| !then.contains(pattern))
        .map(String::as_str)
        .collect()
}

pub fn loosened(
    registry: &Registry,
    before: Option<&Config>,
    after: Option<&Config>,
) -> Vec<String> {
    let Some(before) = before else {
        return Vec::new();
    };
    let Some(after) = after else {
        return vec!["it removes mergelint.toml".to_owned()];
    };
    let mut said = Vec::new();
    rules(registry, before, after, &mut said);
    checks(&before.checks, &after.checks, &mut said);
    depths(before, after, &mut said);
    for pattern in &before.protect {
        if !after.protect.contains(pattern) {
            said.push(format!("it stops protecting {pattern}"));
        }
    }
    for writer in added(&before.writers, &after.writers) {
        said.push(format!("it lets {writer} write records"));
    }
    if before.prefix != after.prefix {
        said.push(format!(
            "it changes the records' prefix from {} to {}",
            before.prefix, after.prefix
        ));
    }
    if after.builds_on_verdicts && !before.builds_on_verdicts {
        said.push("it lets a verdict build on an earlier one".to_owned());
    }
    if after.carries && !before.carries {
        said.push("it lets a verdict carry across a rebase".to_owned());
    }
    if before.forge != after.forge {
        said.push("it changes the forge command".to_owned());
    }
    if before.oracle != after.oracle {
        said.push("it changes the oracle".to_owned());
    }
    said
}

fn rules(registry: &Registry, before: &Config, after: &Config, said: &mut Vec<String>) {
    let (Ok(then), now) = (
        crate::resolve(registry, before),
        crate::resolve(registry, after),
    ) else {
        return;
    };
    let now = match now {
        Ok(now) => now,
        Err(error) => {
            said.push(format!(
                "its mergelint.toml does not resolve to rules: {error}"
            ));
            return;
        }
    };
    let kept: BTreeMap<&RuleId, (Severity, &Options)> = now
        .levels()
        .map(|(rule, severity, options)| (&rule.id, (severity, options)))
        .collect();
    for (rule, severity, options) in then.levels() {
        let id = &rule.id;
        match kept.get(id) {
            None => said.push(format!("it turns {id} off, from {}", severity.word())),
            Some((lower, _)) if *lower < severity => said.push(format!(
                "it turns {id} from {} to {}",
                severity.word(),
                lower.word()
            )),
            Some((_, changed)) => {
                for (name, leeway) in rule.options {
                    if let (Some(was), Some(is)) = (options.get(*name), changed.get(*name)) {
                        said.extend(widened(id, name, *leeway, was, is));
                    }
                }
            }
        }
    }
    for rule in &before.declared {
        if let Some(now) = after.declared.iter().find(|now| now.id == rule.id)
            && (now.demand != rule.demand || now.when != rule.when)
        {
            said.push(format!("it changes what {} judges", rule.id));
        }
    }
}

fn widened(id: &RuleId, name: &str, leeway: Leeway, was: &Setting, is: &Setting) -> Option<String> {
    let option = format!("the option {name} of {id}");
    match (leeway, was, is) {
        (Leeway::AtMost(_), Setting::Number(was), Setting::Number(is)) if is > was => {
            Some(format!("it raises {option} from {was} to {is}"))
        }
        (Leeway::Allows(_), Setting::Flag(false), Setting::Flag(true)) => {
            Some(format!("it turns {option} from false to true"))
        }
        (Leeway::Lets(_), Setting::Text(was), Setting::Text(is)) => {
            let added = beyond(is, was);
            (!added.is_empty()).then(|| format!("it adds {} to {option}", added.join(", ")))
        }
        (Leeway::Holds(_), Setting::Text(was), Setting::Text(is)) => {
            let taken = beyond(was, is);
            (!taken.is_empty()).then(|| format!("it takes {} out of {option}", taken.join(", ")))
        }
        _ => None,
    }
}

fn beyond<'a>(listed: &'a str, than: &str) -> Vec<&'a str> {
    let than = names(than);
    names(listed)
        .into_iter()
        .filter(|name| !than.iter().any(|other| other.eq_ignore_ascii_case(name)))
        .collect()
}

fn checks(before: &[CheckCommand], after: &[CheckCommand], said: &mut Vec<String>) {
    for check in before {
        let Some(now) = after.iter().find(|now| now.name == check.name) else {
            said.push(format!("it removes the check {}", check.name));
            continue;
        };
        if now.run != check.run {
            said.push(format!("it changes what the check {} runs", check.name));
        }
        let narrowed = (check.when.is_empty() && !now.when.is_empty())
            || check.when.iter().any(|pattern| !now.when.contains(pattern));
        if narrowed {
            said.push(format!(
                "it narrows the paths the check {} runs for",
                check.name
            ));
        }
        if now.reuse == Reuse::SamePaths && check.reuse != Reuse::SamePaths {
            said.push(format!(
                "it lets a pass of the check {} hold while its paths are unchanged",
                check.name
            ));
        }
    }
}

fn depths(before: &Config, after: &Config, said: &mut Vec<String>) {
    let names = |config: &Config| -> Vec<String> {
        config
            .verify
            .iter()
            .map(|depth| depth.name.clone())
            .collect()
    };
    let (then_names, now_names) = (names(before), names(after));
    for depth in &before.verify {
        let Some(now) = after.verify.iter().find(|now| now.name == depth.name) else {
            said.push(format!("it removes the depth {}", depth.name));
            continue;
        };
        if !depth.only.is_empty() && now.only.is_empty() {
            said.push(format!("it lets the depth {} take every path", depth.name));
        } else if !depth.only.is_empty() {
            let more = added(&depth.only, &now.only);
            if !more.is_empty() {
                said.push(format!(
                    "it lets the depth {} take paths it did not: {}",
                    depth.name,
                    more.join(", ")
                ));
            }
        }
        if now.ask != depth.ask {
            said.push(format!("it changes what the depth {} asks", depth.name));
        }
    }
    let last = after.verify.len().saturating_sub(1);
    for (place, depth) in after.verify.iter().enumerate() {
        if !then_names.contains(&depth.name) && (place < last || !depth.only.is_empty()) {
            said.push(format!(
                "it adds the depth {}, lighter than what was asked before",
                depth.name
            ));
        }
    }
    let kept_then: Vec<&String> = then_names
        .iter()
        .filter(|name| now_names.contains(name))
        .collect();
    let kept_now: Vec<&String> = now_names
        .iter()
        .filter(|name| then_names.contains(name))
        .collect();
    if kept_then != kept_now {
        said.push("it reorders the depths".to_owned());
    }
}
