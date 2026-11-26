use serde_json::Value;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer {
    pub workspace: Option<&'static [&'static str]>,
    pub external: Option<&'static [&'static str]>,
    pub pure: bool,
}

const fn pure(workspace: &'static [&'static str], external: &'static [&'static str]) -> Layer {
    Layer {
        workspace: Some(workspace),
        external: Some(external),
        pure: true,
    }
}

pub fn layer(folder: &str) -> Option<Layer> {
    let found = match folder {
        "crates/mergelint-model" => pure(&[], &[]),
        "crates/mergelint-engine" => pure(&["mergelint-model"], &[]),
        "crates/mergelint-ports" => pure(&["mergelint-model"], &[]),
        "crates/mergelint-config" => pure(&["mergelint-model"], &["serde", "toml"]),
        "crates/mergelint-runtime" => pure(
            &[
                "mergelint-model",
                "mergelint-engine",
                "mergelint-ports",
                "mergelint-config",
            ],
            &[],
        ),
        "crates/mergelint-fakes" => Layer {
            workspace: Some(&[]),
            external: Some(&["serde_json"]),
            pure: false,
        },
        "crates/mergelint-cli" => Layer {
            workspace: None,
            external: None,
            pure: false,
        },
        "xtask" => Layer {
            workspace: Some(&[]),
            external: None,
            pure: false,
        },
        _ if within(folder, "plugins") => pure(&["mergelint-model", "mergelint-engine"], &[]),
        _ if within(folder, "adapters") => Layer {
            workspace: Some(&["mergelint-model", "mergelint-ports"]),
            external: None,
            pure: false,
        },
        _ => return None,
    };
    Some(found)
}

fn within(folder: &str, group: &str) -> bool {
    folder
        .strip_prefix(group)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub local: bool,
    pub development: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub folder: String,
    pub dependencies: Vec<Dependency>,
}

pub fn packages(root: &Path) -> Result<Vec<Package>, String> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("cargo metadata did not start: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let metadata: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("cargo metadata printed no JSON: {error}"))?;
    let listed = metadata["packages"].as_array().cloned().unwrap_or_default();
    let mut found = Vec::new();
    for package in &listed {
        let manifest = package["manifest_path"].as_str().unwrap_or_default();
        let folder = Path::new(manifest)
            .parent()
            .and_then(|folder| folder.strip_prefix(root).ok())
            .map(|folder| folder.to_string_lossy().replace('\\', "/"))
            .ok_or_else(|| format!("{manifest} is outside the workspace"))?;
        let dependencies = package["dependencies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|dependency| Dependency {
                name: dependency["name"].as_str().unwrap_or_default().to_owned(),
                local: dependency["path"].is_string(),
                development: dependency["kind"].as_str() == Some("dev"),
            })
            .collect();
        found.push(Package {
            name: package["name"].as_str().unwrap_or_default().to_owned(),
            folder,
            dependencies,
        });
    }
    Ok(found)
}

pub fn problems(packages: &[Package]) -> Vec<String> {
    let mut problems = Vec::new();
    for package in packages {
        let Some(layer) = layer(&package.folder) else {
            problems.push(format!(
                "{} is in {}; a package lives in crates/, adapters/<name>, plugins/<name> or xtask, and a new crate under crates/ gets a row in xtask/src/layers.rs",
                package.name, package.folder
            ));
            continue;
        };
        for dependency in &package.dependencies {
            if dependency.name == "mergelint-fakes" && !dependency.development {
                problems.push(format!(
                    "{} ({}) depends on mergelint-fakes outside its tests; the fakes are for tests only",
                    package.name, package.folder
                ));
                continue;
            }
            let allowed = if dependency.local {
                layer.workspace
            } else {
                layer.external
            };
            let plugin_test = dependency.development
                && dependency.local
                && (dependency.name == "mergelint-fakes"
                    || within(&package.folder, "plugins")
                        && dependency.name.starts_with("mergelint-plugin-"));
            let refused = allowed.is_some_and(|names| !names.contains(&dependency.name.as_str()));
            if refused && !plugin_test {
                problems.push(format!(
                    "{} ({}) depends on {}; it may depend only on: {}",
                    package.name,
                    package.folder,
                    dependency.name,
                    allowed.unwrap_or_default().join(", ")
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(folder: &str, dependencies: &[(&str, bool, bool)]) -> Package {
        Package {
            name: folder.rsplit('/').next().unwrap().to_owned(),
            folder: folder.to_owned(),
            dependencies: dependencies
                .iter()
                .map(|(name, local, development)| Dependency {
                    name: (*name).to_owned(),
                    local: *local,
                    development: *development,
                })
                .collect(),
        }
    }

    #[test]
    fn the_engine_may_use_the_model_and_nothing_else() {
        let fine = package(
            "crates/mergelint-engine",
            &[("mergelint-model", true, false)],
        );
        assert!(problems(&[fine]).is_empty());
        let reaching = package(
            "crates/mergelint-engine",
            &[("mergelint-ports", true, false)],
        );
        assert_eq!(problems(&[reaching]).len(), 1);
        let external = package("crates/mergelint-engine", &[("reqwest", false, false)]);
        assert_eq!(problems(&[external]).len(), 1);
    }

    #[test]
    fn a_plugin_reaches_only_the_model_and_the_engine() {
        let fine = package(
            "plugins/pstack",
            &[
                ("mergelint-model", true, false),
                ("mergelint-engine", true, false),
            ],
        );
        assert!(problems(&[fine]).is_empty());
        for refused in ["mergelint-ports", "mergelint-runtime", "mergelint-config"] {
            let reaching = package("plugins/pstack", &[(refused, true, false)]);
            assert_eq!(problems(&[reaching]).len(), 1, "{refused}");
        }
        let external = package("plugins/pstack", &[("serde", false, false)]);
        assert_eq!(problems(&[external]).len(), 1);
    }

    #[test]
    fn a_plugins_tests_may_use_another_plugin_but_its_code_may_not() {
        let test_only = package(
            "plugins/pstack",
            &[("mergelint-plugin-mergelint", true, true)],
        );
        assert!(problems(&[test_only]).is_empty());
        let shipped = package(
            "plugins/pstack",
            &[("mergelint-plugin-mergelint", true, false)],
        );
        assert_eq!(problems(&[shipped]).len(), 1);
    }

    #[test]
    fn any_packages_tests_may_use_the_fakes_but_no_code_may() {
        for folder in [
            "adapters/github",
            "crates/mergelint-runtime",
            "plugins/pstack",
            "crates/mergelint-cli",
        ] {
            let in_tests = package(folder, &[("mergelint-fakes", true, true)]);
            assert!(problems(&[in_tests]).is_empty(), "{folder}");
            let in_code = package(folder, &[("mergelint-fakes", true, false)]);
            assert_eq!(problems(&[in_code]).len(), 1, "{folder}");
        }
    }

    #[test]
    fn an_adapter_reaches_the_ports_and_any_outside_library_but_never_the_engine() {
        let fine = package(
            "adapters/github",
            &[("mergelint-ports", true, false), ("reqwest", false, false)],
        );
        assert!(problems(&[fine]).is_empty());
        let judging = package("adapters/github", &[("mergelint-engine", true, false)]);
        assert_eq!(problems(&[judging]).len(), 1);
    }

    #[test]
    fn the_core_never_depends_on_a_plugin_or_an_adapter() {
        for core in [
            "crates/mergelint-runtime",
            "crates/mergelint-engine",
            "crates/mergelint-config",
        ] {
            for outside in ["mergelint-plugin-pstack", "mergelint-adapter-github"] {
                let reaching = package(core, &[(outside, true, false)]);
                assert_eq!(problems(&[reaching]).len(), 1, "{core} -> {outside}");
            }
        }
    }

    #[test]
    fn only_the_command_wires_everything_together() {
        let command = package(
            "crates/mergelint-cli",
            &[
                ("mergelint-plugin-pstack", true, false),
                ("mergelint-adapter-github", true, false),
            ],
        );
        assert!(problems(&[command]).is_empty());
    }

    #[test]
    fn a_package_in_an_unknown_place_is_refused() {
        for folder in [
            "crates/mergelint-extra",
            "tools/thing",
            "plugins/pstack/inner",
            "plugins",
        ] {
            assert_eq!(problems(&[package(folder, &[])]).len(), 1, "{folder}");
        }
    }
}
