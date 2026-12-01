pub const BASH: &str = "\ndefaults:\n  run:\n    shell: bash\n";

pub fn problems(shown: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !text.contains(BASH) {
        problems.push(format!(
            "{shown} does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level"
        ));
    }
    for (number, line) in text.lines().enumerate() {
        for shell in shells(line).into_iter().filter(|shell| *shell != "bash") {
            problems.push(format!(
                "{shown}:{} runs steps in {shell}, not in bash with pipefail",
                number + 1
            ));
        }
    }
    problems
}

fn shells(line: &str) -> Vec<&str> {
    if line.trim_start().starts_with('#') {
        return Vec::new();
    }
    let mut found = Vec::new();
    for key in ["shell:", "\"shell\":", "'shell':"] {
        for (at, _) in line.match_indices(key) {
            let before = line[..at].trim_end();
            if before.trim_start_matches(['-', ' ']).is_empty() || before.ends_with(['{', ',']) {
                let value = line[at + key.len()..]
                    .split([',', '}', '#'])
                    .next()
                    .unwrap_or_default();
                found.push(value.trim().trim_matches(['"', '\'']));
            }
        }
    }
    found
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

    #[test]
    fn a_shell_named_in_a_flow_mapping_or_a_quoted_key_is_found() {
        let with = "name: ci\n\ndefaults:\n  run:\n    shell: bash\n\n";
        let flowing = format!(
            "{with}jobs:\n  check:\n    defaults: {{run: {{shell: sh}}}}\n    steps:\n      - {{run: echo, shell: pwsh}}\n      - {{ run: echo, \"shell\": 'cmd' }}\n      - {{\n          run: echo,\n          'shell': \"python\"\n        }}\n"
        );
        assert_eq!(
            problems("ci.yml", &flowing),
            [
                "ci.yml:9 runs steps in sh, not in bash with pipefail",
                "ci.yml:11 runs steps in pwsh, not in bash with pipefail",
                "ci.yml:12 runs steps in cmd, not in bash with pipefail",
                "ci.yml:15 runs steps in python, not in bash with pipefail"
            ]
        );
    }

    #[test]
    fn shell_in_a_comment_a_command_or_a_longer_key_is_not_a_shell() {
        let with = "name: ci\n\ndefaults:\n  run:\n    shell: bash\n\n";
        let mentioned = format!(
            "{with}# shell: sh\njobs:\n  check:\n    steps:\n      - run: echo shell: sh\n      - {{ run: echo, shell: bash }}\n        env: {{ myshell: sh }}\n      - run: |\n          echo login shell: zsh\n        shell: bash # with pipefail\n"
        );
        assert!(problems("ci.yml", &mentioned).is_empty());
    }
}
