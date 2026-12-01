pub const TARGETS: [&str; 4] = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-musl",
    "x86_64-unknown-linux-musl",
];

pub const NAMING_TARGETS: [&str; 3] = [
    ".github/workflows/release.yml",
    "install.sh",
    "crates/mergelint-cli/src/update.rs",
];

pub const STATING_VERSION: [&str; 2] = ["plugin.json", ".claude-plugin/plugin.json"];

pub const SKILL: &str = "skills/mergelint.md";

pub const SKILL_ENTRY: &str = "skills/mergelint/SKILL.md";

pub fn cargo_version(manifest: &str) -> Option<&str> {
    let after = manifest.split("[workspace.package]").nth(1)?;
    after.lines().find_map(|line| {
        let value = line.strip_prefix("version = \"")?;
        value.strip_suffix('"')
    })
}

pub fn stated_version(json: &str) -> Option<&str> {
    json.lines().find_map(|line| {
        let value = line.trim().strip_prefix("\"version\": \"")?;
        value.trim_end_matches(',').strip_suffix('"')
    })
}

pub fn skill_version(skill: &str) -> Option<&str> {
    front_matter(skill, "  version: ").map(|value| value.trim_matches('"'))
}

pub fn front_matter<'a>(skill: &'a str, key: &str) -> Option<&'a str> {
    let front = skill.strip_prefix("---\n")?.split("\n---\n").next()?;
    front.lines().find_map(|line| line.strip_prefix(key))
}

pub fn entry_problems(entry: &str, full: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for key in ["name: ", "description: "] {
        let (said, meant) = (front_matter(entry, key), front_matter(full, key));
        if said.is_none() || said != meant {
            problems.push(format!(
                "{SKILL_ENTRY} and {SKILL} give different {}s",
                key.trim_end_matches(": ")
            ));
        }
    }
    if !entry.contains("`mergelint skill`") {
        problems.push(format!(
            "{SKILL_ENTRY} does not send an agent to `mergelint skill`"
        ));
    }
    problems
}

pub fn unnamed(file: &str, text: &str) -> Vec<String> {
    TARGETS
        .iter()
        .filter(|target| !text.contains(*target))
        .map(|target| format!("{file} does not name the release target {target}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_the_workspace_package_and_from_a_plugin_manifest() {
        let manifest = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.1.0\"\nedition = \"2024\"\n";
        assert_eq!(cargo_version(manifest), Some("0.1.0"));
        assert_eq!(cargo_version("[package]\nversion = \"9.9.9\"\n"), None);
        assert_eq!(
            stated_version(
                "{\n  \"name\": \"mergelint\",\n  \"version\": \"0.1.0\",\n  \"x\": 1\n}\n"
            ),
            Some("0.1.0")
        );
        assert_eq!(stated_version("{ \"name\": \"mergelint\" }"), None);
        assert_eq!(
            skill_version(
                "---\nname: mergelint\nmetadata:\n  version: \"0.2.0\"\n---\n\n# mergelint\n  version: \"9\"\n"
            ),
            Some("0.2.0")
        );
        assert_eq!(skill_version("# mergelint\n"), None);
        let full = "---\nname: mergelint\ndescription: Use it.\n---\n\nAll of it.\n";
        let entry = "---\nname: mergelint\ndescription: Use it.\n---\n\nRun `mergelint skill`.\n";
        assert!(entry_problems(entry, full).is_empty());
        assert_eq!(
            entry_problems(&entry.replace("Use it.", "Use it now."), full),
            ["skills/mergelint/SKILL.md and skills/mergelint.md give different descriptions"]
        );
        assert_eq!(
            entry_problems(&entry.replace("`mergelint skill`", "it"), full),
            ["skills/mergelint/SKILL.md does not send an agent to `mergelint skill`"]
        );
        assert_eq!(entry_problems("# mergelint\n", full).len(), 3);
    }

    #[test]
    fn a_file_that_leaves_out_a_target_is_named_with_it() {
        let all = TARGETS.join("\n");
        assert!(unnamed("install.sh", &all).is_empty());
        assert_eq!(
            unnamed("install.sh", &all.replace("x86_64-apple-darwin", "")),
            ["install.sh does not name the release target x86_64-apple-darwin"]
        );
    }
}
