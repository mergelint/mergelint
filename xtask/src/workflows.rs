pub const BASH: &str = "\ndefaults:\n  run:\n    shell: bash\n";

pub fn problems(shown: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !text.contains(BASH) {
        problems.push(format!(
            "{shown} does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level"
        ));
    }
    for (number, line) in text.lines().enumerate() {
        let key = line.trim_start().trim_start_matches("- ");
        if let Some(shell) = key.strip_prefix("shell:").map(str::trim)
            && shell != "bash"
        {
            problems.push(format!(
                "{shown}:{} runs steps in {shell}, not in bash with pipefail",
                number + 1
            ));
        }
    }
    problems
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
                problems("ci.yml", without)[0],
                "ci.yml does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level"
            );
        }
        let overridden = format!(
            "{with}    steps:\n      - run: false | true\n        shell: sh\n      - shell: pwsh\n        run: echo\n"
        );
        assert_eq!(
            problems("ci.yml", &overridden),
            [
                "ci.yml:10 runs steps in sh, not in bash with pipefail",
                "ci.yml:11 runs steps in pwsh, not in bash with pipefail"
            ]
        );
        let said_again = format!("{with}      - run: echo\n        shell: bash\n");
        assert!(problems("ci.yml", &said_again).is_empty());
    }
}
