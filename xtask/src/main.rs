mod layers;
mod pages;
mod release;
mod source;
mod workflows;

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const USAGE: &str = "Usage: cargo xtask <command>

Commands:
  rules  Check dependency directions, purity, source rules, workflows and pages
  check  Run formatting, clippy, the tests and the rules
";

fn main() -> ExitCode {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["rules"] => finish(rules(&root)),
        ["check"] => finish(check(&root)),
        _ => {
            say(USAGE);
            ExitCode::from(2)
        }
    }
}

fn say(text: &str) {
    let _ = io::stdout().lock().write_all(text.as_bytes());
}

fn finish(problems: Vec<String>) -> ExitCode {
    if problems.is_empty() {
        say("ok\n");
        return ExitCode::SUCCESS;
    }
    for problem in &problems {
        say(&format!("FAIL {problem}\n"));
    }
    ExitCode::from(1)
}

fn check(root: &Path) -> Vec<String> {
    let steps: [&[&str]; 4] = [
        &["fmt", "--all", "--check"],
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        &[
            "clippy",
            "--workspace",
            "--lib",
            "--bins",
            "--locked",
            "--",
            "-D",
            "clippy::unwrap_used",
            "-D",
            "clippy::expect_used",
            "-D",
            "clippy::panic",
        ],
        &["test", "--workspace", "--locked"],
    ];
    let mut problems = Vec::new();
    for step in steps {
        let passed = Command::new("cargo")
            .args(step)
            .current_dir(root)
            .status()
            .is_ok_and(|status| status.success());
        if !passed {
            problems.push(format!("cargo {}", step.join(" ")));
        }
    }
    problems.extend(rules(root));
    problems
}

fn rules(root: &Path) -> Vec<String> {
    let packages = match layers::packages(root) {
        Ok(packages) => packages,
        Err(problem) => return vec![problem],
    };
    let mut problems = layers::problems(&packages);
    for package in &packages {
        let pure = layers::layer(&package.folder).is_some_and(|layer| layer.pure);
        for file in rust_files(&root.join(&package.folder)) {
            let shown = file
                .strip_prefix(root)
                .unwrap_or(&file)
                .display()
                .to_string();
            match fs::read_to_string(&file) {
                Ok(text) => problems.extend(source::problems(&shown, &text, pure)),
                Err(error) => problems.push(format!("{shown} could not be read: {error}")),
            }
        }
    }
    let mut pages = files(&root.join("docs"), "md");
    pages.extend(files(&root.join("skills"), "md"));
    if let Ok(entries) = fs::read_dir(root) {
        pages.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
            path.is_file() && path.extension().is_some_and(|extension| extension == "md")
        }));
    }
    problems.extend(release_problems(root));
    let mut workflows = files(&root.join(".github/workflows"), "yml");
    workflows.extend(files(&root.join(".github/workflows"), "yaml"));
    for workflow in workflows {
        let shown = workflow
            .strip_prefix(root)
            .unwrap_or(&workflow)
            .display()
            .to_string();
        match fs::read_to_string(&workflow) {
            Ok(text) => problems.extend(workflows::problems(&shown, &text)),
            Err(error) => problems.push(format!("{shown} could not be read: {error}")),
        }
    }
    for page in pages {
        let shown = page
            .strip_prefix(root)
            .unwrap_or(&page)
            .display()
            .to_string();
        match fs::read_to_string(&page) {
            Ok(text) => problems.extend(pages::problems(&shown, &text)),
            Err(error) => problems.push(format!("{shown} could not be read: {error}")),
        }
    }
    problems
}

fn rust_files(folder: &Path) -> Vec<PathBuf> {
    files(folder, "rs")
}

fn files(folder: &Path, kind: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(next) = waiting.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    waiting.push(path);
                }
            } else if path.extension().is_some_and(|extension| extension == kind) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn release_problems(root: &Path) -> Vec<String> {
    let read = |file: &str| {
        fs::read_to_string(root.join(file))
            .map_err(|error| format!("{file} could not be read: {error}"))
    };
    let mut problems = Vec::new();
    for file in release::NAMING_TARGETS {
        match read(file) {
            Ok(text) => problems.extend(release::unnamed(file, &text)),
            Err(problem) => problems.push(problem),
        }
    }
    let version = match read("Cargo.toml")
        .map(|manifest| release::cargo_version(&manifest).map(str::to_owned))
    {
        Ok(Some(version)) => version,
        Ok(None) => {
            return [
                problems,
                vec!["Cargo.toml states no [workspace.package] version".to_owned()],
            ]
            .concat();
        }
        Err(problem) => return [problems, vec![problem]].concat(),
    };
    match read(release::SKILL).map(|skill| release::skill_version(&skill).map(str::to_owned)) {
        Ok(Some(stated)) if stated == version => {}
        Ok(stated) => problems.push(format!(
            "{} states the version {} in its metadata, and Cargo.toml {version}",
            release::SKILL,
            stated.as_deref().unwrap_or("nothing")
        )),
        Err(problem) => problems.push(problem),
    }
    match (read(release::SKILL_ENTRY), read(release::SKILL)) {
        (Ok(entry), Ok(full)) => problems.extend(release::entry_problems(&entry, &full)),
        (Err(problem), _) | (_, Err(problem)) => problems.push(problem),
    }
    for file in release::STATING_VERSION {
        match read(file).map(|json| release::stated_version(&json).map(str::to_owned)) {
            Ok(Some(stated)) if stated == version => {}
            Ok(stated) => problems.push(format!(
                "{file} states the version {}, and Cargo.toml {version}",
                stated.as_deref().unwrap_or("nothing")
            )),
            Err(problem) => problems.push(problem),
        }
    }
    problems
}
