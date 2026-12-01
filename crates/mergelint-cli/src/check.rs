use crate::forge::Forge;
use crate::plugins;
use crate::{note, oracle};
use mergelint_adapter_local::Local;
use mergelint_config::Config;
use mergelint_engine::Ruleset;
use mergelint_runtime::{
    Askers, Bench, Checked, Checking, Machine, Run, Told, Tried, check, rehearse, resolve,
};
use std::fs;
use std::path::Path;

const FILE: &str = "mergelint.toml";

pub fn config() -> Result<Config, String> {
    let text = fs::read_to_string(FILE)
        .map_err(|error| format!("{FILE} could not be read in this directory: {error}"))?;
    mergelint_config::parse(&text).map_err(|error| format!("{FILE}: {error}"))
}

pub fn settled() -> Result<(Config, Forge), String> {
    settled_with_rules().map(|(config, forge, _)| (config, forge))
}

pub fn reached(here: &Config) -> Result<Config, String> {
    match Local::new(Path::new(".")).on_the_default_branch(FILE) {
        Ok(Some(text)) => mergelint_config::parse(&text)
            .map_err(|error| format!("{FILE} on the default branch, as git has it here: {error}")),
        Ok(None) => Ok(here.clone()),
        Err(_) if here.forge.is_none() => Ok(here.clone()),
        Err(unknown) => Err(format!(
            "{FILE} here names a [forge] command, and git cannot say which one the default branch names: {unknown}; mergelint runs no forge command a change brings, so run it at the top of the checkout, with refs/remotes/origin/HEAD set by `git remote set-head origin --auto`"
        )),
    }
}

pub fn forged_here(here: &Config) -> bool {
    here.forge.is_some()
        && matches!(
            Local::new(Path::new(".")).on_the_default_branch(FILE),
            Ok(None)
        )
}

pub fn settled_with_rules() -> Result<(Config, Forge, Option<Config>), String> {
    let here = config()?;
    let forge = Forge::of(&reached(&here)?)?;
    let Some(text) = forge.rules().rules().map_err(|error| error.to_string())? else {
        return Ok((here, forge, None));
    };
    let ruled = mergelint_config::parse(&text)
        .map_err(|error| format!("{FILE} on the default branch: {error}"))?;
    let config = Config {
        checks: here.checks,
        ..ruled.clone()
    };
    let forge = Forge::of(&config)?;
    Ok((config, forge, Some(ruled)))
}

pub fn process<'a>(
    registry: &'a mergelint_engine::Registry,
    ruled: &'a Option<Config>,
    forge: &'a Forge,
) -> Option<mergelint_runtime::Process<'a>> {
    Some(mergelint_runtime::Process {
        registry,
        before: ruled.as_ref(),
        source: forge.rules(),
    })
}

pub fn machine(local: &Local) -> Machine<'_> {
    Machine {
        checkout: local,
        runner: local,
        cache: local,
    }
}

pub fn rules(config: &Config) -> Result<Ruleset, String> {
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    resolve(&registry, config).map_err(|error| format!("{FILE}: {error}"))
}

pub fn try_out(fresh: bool, only: Option<&[String]>) -> Result<Tried, String> {
    let local = Local::new(Path::new("."));
    let mut config = config()?;
    if let Some(only) = only {
        if let Some(unknown) = only
            .iter()
            .find(|name| !config.checks.iter().any(|check| &check.name == *name))
        {
            return Err(format!("{FILE} declares no check named {unknown}"));
        }
        config.checks.retain(|check| only.contains(&check.name));
    }
    rehearse(machine(&local), &config, fresh).map_err(|error| error.to_string())
}

pub fn record(reference: &str, fresh: bool, told: Told<'_>) -> Result<Checking, String> {
    let (config, forge, ruled) = settled_with_rules()?;
    let registry = plugins::registry().map_err(|error| error.to_string())?;
    let reference = &crate::forge::resolved(reference)?;
    let local = Local::new(Path::new("."));
    let rules = rules(&config);
    let jev = oracle::of(&config)?;
    let bench = Bench {
        changes: forge.changes(),
        records: forge.records(),
        machine: machine(&local),
        rules: rules.as_ref().ok(),
        askers: Askers {
            oracle: oracle::port(&jev),
            commands: Some(&local),
            process: process(&registry, &ruled, &forge),
        },
    };
    check(bench, reference, &config, fresh, told).map_err(|error| error.to_string())
}

fn printed(text: &mut String, run: &Run, passed: bool) {
    let how = if passed { " (passed)" } else { "" };
    text.push_str(&format!("---- {}: {}{how}\n", run.name, run.run));
    text.push_str(&run.output);
    if !run.output.ends_with('\n') {
        text.push('\n');
    }
}

fn shown(tried: &Tried, show: bool) -> String {
    if let Some(why) = &tried.unremembered {
        note(&format!(
            "mergelint: passes are not remembered here, so every check runs each time: {why}\n"
        ));
    }
    let mut text = String::new();
    if show {
        for run in &tried.passed {
            printed(&mut text, run, true);
        }
    }
    for run in &tried.failed {
        printed(&mut text, run, false);
    }
    if !tried.passed.is_empty() {
        text.push_str(&format!("ran and passed: {}\n", names(&tried.passed)));
    }
    if !tried.reused.is_empty() {
        text.push_str(&format!(
            "not run again, passed earlier on exactly these files: {} (--fresh runs them)\n",
            tried.reused.join(", ")
        ));
    }
    if !tried.reused_by_paths.is_empty() {
        text.push_str(&format!(
            "not run again, passed earlier on exactly these files under their paths: {} (--fresh runs them)\n",
            tried.reused_by_paths.join(", ")
        ));
    }
    if !tried.skipped.is_empty() {
        text.push_str(&format!(
            "not run, not for the paths this change touches: {}\n",
            tried.skipped.join(", ")
        ));
    }
    if tried.unscoped {
        note(
            "mergelint: checks that name paths ran too, because git here cannot say which paths this work touches since it left the default branch (refs/remotes/origin/HEAD)\n",
        );
    }
    text
}

fn names(runs: &[Run]) -> String {
    let names: Vec<&str> = runs.iter().map(|run| run.name.as_str()).collect();
    names.join(", ")
}

pub fn render_tried(tried: &Tried, show: bool) -> String {
    let last = if tried.failed.is_empty() {
        "checks passed; nothing was recorded\n".to_owned()
    } else {
        format!(
            "checks failed: {}; nothing was recorded\n",
            names(&tried.failed)
        )
    };
    shown(tried, show) + &last
}

pub fn render_recorded(checked: &Checked, show: bool) -> String {
    let last = if checked.tried.failed.is_empty() {
        format!("checks passed at {}; recorded\n", checked.head)
    } else {
        format!(
            "checks failed at {}: {}; recorded\n",
            checked.head,
            names(&checked.tried.failed)
        )
    };
    let replaced = match &checked.replaced {
        Some(Ok(earlier)) => format!(
            "the same change as {earlier}, replayed on a new base; recorded as replacing it\n"
        ),
        Some(Err((earlier, why))) => format!("not recorded as replacing {earlier}: {why}\n"),
        None => String::new(),
    };
    shown(&checked.tried, show) + &replaced + &now(&checked.standing) + &last
}

pub fn now(standing: &Result<String, String>) -> String {
    match standing {
        Ok(standing) => format!("now: {standing}\n"),
        Err(why) => {
            note(&format!(
                "mergelint: the record is written, but where the change stands is not said: {why}; ask `mergelint next`\n"
            ));
            String::new()
        }
    }
}
