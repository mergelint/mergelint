pub const BASH: &str = "\ndefaults:\n  run:\n    shell: bash\n";

pub fn problems(shown: &str, text: &str) -> Vec<String> {
    if text.contains(BASH) {
        Vec::new()
    } else {
        vec![format!(
            "{shown} does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level"
        )]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workflow_runs_its_steps_in_bash_with_pipefail_or_is_named() {
        let with = "name: ci\n\ndefaults:\n  run:\n    shell: bash\n\njobs: {}\n";
        assert!(problems("ci.yml", with).is_empty());
        for without in [
            "name: ci\n\njobs: {}\n",
            "name: ci\njobs:\n  check:\n    defaults:\n      run:\n        shell: bash\n",
            "name: ci\n\ndefaults:\n  run:\n    shell: sh\n",
        ] {
            assert_eq!(
                problems("ci.yml", without),
                [
                    "ci.yml does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level"
                ]
            );
        }
    }
}
