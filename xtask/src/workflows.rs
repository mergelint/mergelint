use saphyr::{LoadableYamlNode, Scalar, Yaml};

pub fn problems(shown: &str, text: &str) -> Vec<String> {
    let documents = match Yaml::load_from_str(text) {
        Ok(documents) => documents,
        Err(error) => return vec![format!("{shown} is not YAML that can be read: {error}")],
    };
    let workflow = documents.first().unwrap_or(&Yaml::BadValue);
    let mut problems = Vec::new();
    if default_shell(workflow).and_then(word) != Some("bash") {
        problems.push(format!(
            "{shown} does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level"
        ));
    }
    for (path, shell) in named_shells(workflow) {
        match word(shell) {
            Some("bash") => {}
            Some(other) => problems.push(format!(
                "{shown}: {path} runs steps in {other}, not in bash with pipefail"
            )),
            None => problems.push(format!(
                "{shown}: {path} names no shell, so its steps do not run in bash with pipefail"
            )),
        }
    }
    problems
}

fn named_shells<'a>(workflow: &'a Yaml<'a>) -> Vec<(String, &'a Yaml<'a>)> {
    let mut named = Vec::new();
    let Some(Yaml::Mapping(jobs)) = workflow.as_mapping_get("jobs") else {
        return named;
    };
    for (id, job) in jobs {
        let id = word(id).unwrap_or("?");
        if let Some(shell) = default_shell(job) {
            named.push((format!("jobs.{id}.defaults.run.shell"), shell));
        }
        if let Some(Yaml::Sequence(steps)) = job.as_mapping_get("steps") {
            for (at, step) in steps.iter().enumerate() {
                if let Some(shell) = step.as_mapping_get("shell") {
                    named.push((format!("jobs.{id}.steps[{at}].shell"), shell));
                }
            }
        }
    }
    named
}

fn default_shell<'a>(node: &'a Yaml<'a>) -> Option<&'a Yaml<'a>> {
    node.as_mapping_get("defaults")?
        .as_mapping_get("run")?
        .as_mapping_get("shell")
}

fn word<'a>(node: &'a Yaml<'a>) -> Option<&'a str> {
    match node {
        Yaml::Value(Scalar::String(text)) => Some(text),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASH: &str = "name: ci\n\ndefaults:\n  run:\n    shell: bash\n\n";

    #[test]
    fn a_workflow_runs_its_steps_in_bash_with_pipefail_or_is_named() {
        assert!(problems("ci.yml", &format!("{BASH}jobs: {{}}\n")).is_empty());
        for without in [
            "name: ci\n\njobs: {}\n",
            "name: ci\njobs:\n  check:\n    defaults:\n      run:\n        shell: bash\n",
            "name: ci\n\ndefaults:\n  run:\n    shell: sh\n",
            "name: ci\n\ndefaults:\n  run:\n    shell: bash -e {0}\n",
            "",
        ] {
            assert_eq!(
                problems("ci.yml", without)[0],
                "ci.yml does not run its steps in bash with pipefail; give it `defaults: run: shell: bash` at the top level",
                "{without}"
            );
        }
        let unread = problems("ci.yml", "name: [ci\n");
        assert_eq!(unread.len(), 1);
        assert!(
            unread[0].starts_with("ci.yml is not YAML that can be read: "),
            "{unread:?}"
        );
        let overridden = format!(
            "{BASH}jobs:\n  check:\n    steps:\n      - run: false | true\n        shell: sh\n      - shell: pwsh\n        run: echo\n      - run: echo\n        shell: bash\n"
        );
        assert_eq!(
            problems("ci.yml", &overridden),
            [
                "ci.yml: jobs.check.steps[0].shell runs steps in sh, not in bash with pipefail",
                "ci.yml: jobs.check.steps[1].shell runs steps in pwsh, not in bash with pipefail"
            ]
        );
    }

    #[test]
    fn a_shell_is_found_however_the_yaml_spells_it() {
        let spelled = format!(
            "{BASH}jobs:\n  check:\n    defaults: {{run: {{shell: sh}}}}\n    steps:\n      - {{run: echo, shell: pwsh}}\n      - {{ run: echo, \"shell\": 'cmd' }}\n      - &python\n        'shell': \"python\"\n      - *python\n      - shell: bash -e {{0}}\n      - shell: 1\n"
        );
        assert_eq!(
            problems("ci.yml", &spelled),
            [
                "ci.yml: jobs.check.defaults.run.shell runs steps in sh, not in bash with pipefail",
                "ci.yml: jobs.check.steps[0].shell runs steps in pwsh, not in bash with pipefail",
                "ci.yml: jobs.check.steps[1].shell runs steps in cmd, not in bash with pipefail",
                "ci.yml: jobs.check.steps[2].shell runs steps in python, not in bash with pipefail",
                "ci.yml: jobs.check.steps[3].shell runs steps in python, not in bash with pipefail",
                "ci.yml: jobs.check.steps[4].shell runs steps in bash -e {0}, not in bash with pipefail",
                "ci.yml: jobs.check.steps[5].shell names no shell, so its steps do not run in bash with pipefail"
            ]
        );
    }

    #[test]
    fn shell_in_a_comment_a_command_or_another_key_is_not_a_shell() {
        let mentioned = format!(
            "{BASH}# shell: sh\njobs:\n  check:\n    steps:\n      - run: \"echo a, shell: sh\"\n      - run: 'jq \"{{shell: .x}}\"'\n      - run: |\n          shell: zsh\n        shell: bash # with pipefail\n      - uses: some/action@v1\n        with: {{ shell: sh }}\n        env: {{ myshell: sh }}\n"
        );
        assert_eq!(problems("ci.yml", &mentioned), Vec::<String>::new());
    }
}
