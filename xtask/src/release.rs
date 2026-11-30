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

pub const SKILL: &str = "skills/mergelint/SKILL.md";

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
    let front = skill.strip_prefix("---\n")?.split("\n---\n").next()?;
    front.lines().find_map(|line| {
        let value = line.strip_prefix("  version: ")?;
        Some(value.trim_matches('"'))
    })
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
