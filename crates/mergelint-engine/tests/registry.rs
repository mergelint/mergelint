use mergelint_engine::{
    Asked, Judgment, Next, Plugin, PresetDefinition, Registry, RegistryError, RuleDefinition,
    evaluate, next,
};
use mergelint_model::{
    Actor, Answer, Answers, Approval, Change, DeclaredRule, Demand, Found, Leeway, Level,
    Likelihood, Options, Part, RuleId, Runs, Setting, SettingKind, Severity, Sha, Wanted,
};

fn change() -> Change {
    Change {
        head: Sha::parse(&"a".repeat(40)).unwrap(),
        author: Actor::Agent("worker".to_owned()),
        title: "fix: stop the flicker".to_owned(),
        body: "The list flickered.".to_owned(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    }
}

fn always(_: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    match options.get("word") {
        Some(Setting::Text(word)) => vec![Found::author(word.clone(), "say it")],
        _ => vec![Found::author("always".to_owned(), "do it")],
    }
}

fn never(_: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    Vec::new()
}

fn body(change: &Change) -> String {
    change.body.clone()
}

fn sample() -> Plugin {
    Plugin {
        name: "sample",
        rules: vec![
            RuleDefinition {
                name: "always",
                summary: "Always finds something.",
                options: &[("word", Leeway::Lets("always"))],
                reads: &[],
                judgment: Judgment::Facts(always),
            },
            RuleDefinition {
                name: "never",
                summary: "Never finds anything.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(never),
            },
            RuleDefinition {
                name: "kind",
                summary: "The description is kind.",
                options: &[],
                reads: &[],
                judgment: Judgment::Answer(Asked {
                    ask: "Is this text kind?",
                    otherwise: "the description is not kind",
                    action: None,
                    state: body,
                }),
            },
        ],
        presets: vec![PresetDefinition {
            name: "recommended",
            levels: &[
                ("sample/always", Severity::Error),
                ("sample/never", Severity::Error),
            ],
        }],
    }
}

fn id(text: &str) -> RuleId {
    RuleId::parse(text).unwrap()
}

fn level(rule: &str, severity: Severity, options: &[(&str, Setting)]) -> Level {
    Level {
        rule: id(rule),
        severity,
        options: options
            .iter()
            .map(|(name, setting)| ((*name).to_owned(), setting.clone()))
            .collect(),
    }
}

fn recommended() -> [String; 1] {
    ["sample/recommended".to_owned()]
}

fn registry() -> Registry {
    Registry::with([sample()]).unwrap()
}

#[test]
fn a_preset_turns_its_rules_on_and_an_error_finding_blocks() {
    let ruleset = registry().ruleset(&recommended(), &[]).unwrap();
    let report = evaluate(&change(), &ruleset, &Answers::new());
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].rule, id("sample/always"));
    assert_eq!(report.findings[0].severity, Severity::Error);
    assert!(report.blocked());
}

#[test]
fn a_level_of_the_repository_overrides_the_presets() {
    let warned = registry()
        .ruleset(
            &recommended(),
            &[level("sample/always", Severity::Warn, &[])],
        )
        .unwrap();
    let report = evaluate(&change(), &warned, &Answers::new());
    assert_eq!(report.findings[0].severity, Severity::Warn);
    assert!(!report.blocked());
    let off = registry()
        .ruleset(
            &recommended(),
            &[level("sample/always", Severity::Off, &[])],
        )
        .unwrap();
    assert!(
        evaluate(&change(), &off, &Answers::new())
            .findings
            .is_empty()
    );
}

#[test]
fn a_rule_receives_the_options_the_repository_gave_it() {
    let word = [("word", Setting::Text("ours".to_owned()))];
    let levels = [level("sample/always", Severity::Error, &word)];
    let ruleset = registry().ruleset(&recommended(), &levels).unwrap();
    let report = evaluate(&change(), &ruleset, &Answers::new());
    assert_eq!(report.findings[0].message, "ours");
}

#[test]
fn an_option_left_out_or_naming_nothing_is_the_one_the_rule_declares() {
    for given in [&[][..], &[("word", Setting::Text(" , ".to_owned()))]] {
        let levels = [level("sample/always", Severity::Error, given)];
        let ruleset = registry().ruleset(&[], &levels).unwrap();
        let report = evaluate(&change(), &ruleset, &Answers::new());
        assert_eq!(report.findings[0].message, "always", "{given:?}");
        assert_eq!(report.findings[0].action, "say it", "{given:?}");
    }
}

#[test]
fn an_option_the_rule_does_not_declare_or_of_the_wrong_kind_is_refused() {
    let undeclared = [level(
        "sample/never",
        Severity::Error,
        &[("word", Setting::Text("x".to_owned()))],
    )];
    assert_eq!(
        registry().ruleset(&[], &undeclared).unwrap_err(),
        RegistryError::UnknownOption {
            rule: id("sample/never"),
            option: "word".to_owned()
        }
    );
    let number = [level(
        "sample/always",
        Severity::Error,
        &[("word", Setting::Number(3))],
    )];
    assert_eq!(
        registry().ruleset(&[], &number).unwrap_err(),
        RegistryError::WrongOption {
            rule: id("sample/always"),
            option: "word".to_owned(),
            wants: SettingKind::Text
        }
    );
}

#[test]
fn nothing_is_on_until_a_preset_or_a_level_names_it() {
    let ruleset = registry().ruleset(&[], &[]).unwrap();
    assert_eq!(ruleset.rules().count(), 0);
}

#[test]
fn an_unknown_preset_or_rule_is_refused_by_name() {
    assert_eq!(
        registry()
            .ruleset(&["sample/strict".to_owned()], &[])
            .unwrap_err(),
        RegistryError::UnknownPreset("sample/strict".to_owned())
    );
    assert_eq!(
        registry()
            .ruleset(&[], &[level("sample/missing", Severity::Error, &[])])
            .unwrap_err(),
        RegistryError::UnknownRule("sample/missing".to_owned())
    );
}

#[test]
fn two_plugins_cannot_define_the_same_rule_and_names_are_checked() {
    assert_eq!(
        Registry::with([sample(), sample()]).unwrap_err(),
        RegistryError::DuplicateRule(id("sample/always"))
    );
    let shouting = Plugin {
        name: "Sample",
        rules: sample().rules,
        presets: Vec::new(),
    };
    assert_eq!(
        Registry::with([shouting]).unwrap_err(),
        RegistryError::InvalidName("Sample/always".to_owned())
    );
}

fn asked(probability: Option<f64>) -> Vec<(Severity, String)> {
    let ruleset = registry()
        .ruleset(&[], &[level("sample/kind", Severity::Error, &[])])
        .unwrap();
    let questions = ruleset.questions(&change());
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].rule, id("sample/kind"));
    assert_eq!(questions[0].ask, "Is this text kind?");
    assert_eq!(questions[0].state, "The list flickered.");
    let answers: Answers = probability
        .map(|probability| {
            (
                id("sample/kind"),
                Ok(Answer::Likelihood(
                    Likelihood::from_probability(probability).unwrap(),
                )),
            )
        })
        .into_iter()
        .collect();
    evaluate(&change(), &ruleset, &answers)
        .findings
        .into_iter()
        .map(|finding| (finding.severity, finding.message))
        .collect()
}

#[test]
fn a_likely_yes_finds_nothing_and_a_likely_no_finds_at_the_rules_level() {
    assert!(asked(Some(0.95)).is_empty());
    assert_eq!(
        asked(Some(0.05)),
        [(Severity::Error, "the description is not kind".to_owned())]
    );
}

#[test]
fn an_unsure_or_missing_answer_warns_and_never_blocks() {
    assert_eq!(
        asked(Some(0.5)),
        [(
            Severity::Warn,
            "the answer to \"Is this text kind?\" was unsure, at 0.500".to_owned()
        )]
    );
    assert_eq!(
        asked(None),
        [(
            Severity::Warn,
            "not judged: no oracle answered \"Is this text kind?\"".to_owned()
        )]
    );
}

fn declared(when: &[&str], demand: Demand) -> DeclaredRule {
    DeclaredRule {
        id: id("team/ours"),
        summary: "Ours.".to_owned(),
        severity: Severity::Error,
        when: when.iter().map(|pattern| (*pattern).to_owned()).collect(),
        demand,
    }
}

fn judged(rule: &DeclaredRule, change: &Change, answers: &Answers) -> Vec<String> {
    let mut registry = registry();
    registry.declare(rule).unwrap();
    let ruleset = registry
        .ruleset(&[], &[level("team/ours", Severity::Error, &[])])
        .unwrap();
    evaluate(change, &ruleset, answers)
        .findings
        .into_iter()
        .map(|finding| finding.message)
        .collect()
}

#[test]
fn a_heading_markdown_shows_is_found_whatever_code_or_comment_comes_before_it() {
    let rule = declared(&[], Demand::Heading("Plan".to_owned()));
    for before in [
        "```cargo test``` passes.\n",
        "- ```sh\n  cargo test\n  ```\n",
        "1. ```sh\n   cargo test\n   ```\n",
        "> ```\n> code\n> ```\n",
        "\t```\n",
        "<!--\n```\n-->\n",
        "```\ncode\n```\n",
        "- ```\n  never closed in the item\n\n",
    ] {
        let mut described = change();
        described.body = format!("{before}\n## Plan\nBackfill first.\n");
        assert!(
            judged(&rule, &described, &Answers::new()).is_empty(),
            "{before:?}"
        );
    }
}

#[test]
fn a_declared_rule_requires_a_heading_in_the_description() {
    let rule = declared(&[], Demand::Heading("Migration plan".to_owned()));
    assert_eq!(
        judged(&rule, &change(), &Answers::new()),
        ["the description has no heading \"Migration plan\""]
    );
    for body in [
        "## Migration plan\nBackfill first.",
        "intro\n### Migration plan  \n",
    ] {
        let mut planned = change();
        planned.body = body.to_owned();
        assert!(
            judged(&rule, &planned, &Answers::new()).is_empty(),
            "{body}"
        );
    }
    let mut mentioned = change();
    mentioned.body = "The Migration plan is below.\n## Migration plans\n".to_owned();
    assert_eq!(judged(&rule, &mentioned, &Answers::new()).len(), 1);
}

#[test]
fn a_declared_rule_applies_only_when_a_changed_path_matches() {
    let rule = declared(
        &["db/migrations/**", "schema.sql"],
        Demand::Heading("Migration plan".to_owned()),
    );
    let mut elsewhere = change();
    elsewhere.paths = vec!["src/list.rs".to_owned()];
    assert!(judged(&rule, &elsewhere, &Answers::new()).is_empty());
    let mut migrating = change();
    migrating.paths = vec!["src/list.rs".to_owned(), "db/migrations/001.sql".to_owned()];
    assert_eq!(judged(&rule, &migrating, &Answers::new()).len(), 1);
}

#[test]
fn a_declared_rule_requires_a_change_to_one_of_its_paths_alongside() {
    let rule = declared(
        &["src/**"],
        Demand::Paths(vec!["CHANGELOG.md".to_owned(), "changes/**".to_owned()]),
    );
    let mut docs_only = change();
    docs_only.paths = vec!["docs/usage.md".to_owned()];
    assert!(judged(&rule, &docs_only, &Answers::new()).is_empty());
    let mut code_only = change();
    code_only.paths = vec!["src/list.rs".to_owned(), "docs/usage.md".to_owned()];
    assert_eq!(
        judged(&rule, &code_only, &Answers::new()),
        ["the change touches none of CHANGELOG.md, changes/**"]
    );
    for alongside in ["CHANGELOG.md", "changes/list/flicker.md"] {
        let mut noted = change();
        noted.paths = vec!["src/list.rs".to_owned(), alongside.to_owned()];
        assert!(
            judged(&rule, &noted, &Answers::new()).is_empty(),
            "{alongside}"
        );
    }
    let mut nested = change();
    nested.paths = vec!["src/list.rs".to_owned(), "docs/CHANGELOG.md".to_owned()];
    assert_eq!(judged(&rule, &nested, &Answers::new()).len(), 1);
}

#[test]
fn a_declared_rule_requires_one_of_its_people_to_approve_the_head() {
    let rule = declared(
        &[".github/workflows/**"],
        Demand::Approval(vec!["alice".to_owned(), "bob".to_owned()]),
    );
    let earlier = Sha::parse(&"b".repeat(40)).unwrap();
    let mut registry = registry();
    registry.declare(&rule).unwrap();
    let ruleset = registry
        .ruleset(&[], &[level("team/ours", Severity::Error, &[])])
        .unwrap();
    let approving = |by: &str, at: &Sha| {
        let mut workflow = change();
        workflow.paths = vec![".github/workflows/ci.yml".to_owned()];
        workflow.proposed.approvals = vec![Approval {
            by: by.to_owned(),
            at: at.clone(),
        }];
        next(&evaluate(&workflow, &ruleset, &Answers::new()))
    };
    let head = change().head;
    assert_eq!(approving("Alice", &head), Next::Done);
    assert_eq!(approving("bob", &head), Next::Done);
    let waiting = Next::Wait {
        because: format!(
            "team/ours keeps the change for a person to decide: mergelint lands it only once alice or bob approves it on the forge at {head}, and otherwise a person merges it there"
        ),
    };
    assert_eq!(approving("alice", &earlier), waiting);
    assert_eq!(approving("carol", &head), waiting);
    let mut elsewhere = change();
    elsewhere.paths = vec!["src/list.rs".to_owned()];
    assert_eq!(
        next(&evaluate(&elsewhere, &ruleset, &Answers::new())),
        Next::Done
    );
}

#[test]
fn a_declared_rule_asks_its_question_about_the_part_it_names() {
    let asking = |about| {
        declared(
            &["db/**"],
            Demand::Answer {
                ask: "Is it kind?".to_owned(),
                otherwise: "it is not kind".to_owned(),
                about,
            },
        )
    };
    let mut migrating = change();
    migrating.paths = vec!["db/001.sql".to_owned()];
    let states = [
        (Part::Title, "fix: stop the flicker"),
        (Part::Body, "The list flickered."),
        (
            Part::Description,
            "fix: stop the flicker\n\nThe list flickered.",
        ),
    ];
    for (about, state) in states {
        let mut registry = registry();
        registry.declare(&asking(about)).unwrap();
        let ruleset = registry
            .ruleset(&[], &[level("team/ours", Severity::Error, &[])])
            .unwrap();
        assert_eq!(ruleset.questions(&migrating)[0].state, state);
        assert!(ruleset.questions(&change()).is_empty());
    }
    let no: Answers = [(
        id("team/ours"),
        Ok(Answer::Likelihood(
            Likelihood::from_probability(0.1).unwrap(),
        )),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        judged(&asking(Part::Title), &migrating, &no),
        ["it is not kind"]
    );
    assert!(judged(&asking(Part::Title), &change(), &no).is_empty());
}

#[test]
fn a_declared_rule_cannot_take_a_plugins_name_or_an_existing_id() {
    let mut registry = registry();
    let mut borrowed = declared(&[], Demand::Heading("Plan".to_owned()));
    borrowed.id = id("sample/ours");
    assert_eq!(
        registry.declare(&borrowed).unwrap_err(),
        RegistryError::PluginsName(id("sample/ours"))
    );
    let ours = declared(&[], Demand::Heading("Plan".to_owned()));
    registry.declare(&ours).unwrap();
    assert_eq!(
        registry.declare(&ours).unwrap_err(),
        RegistryError::DuplicateRule(id("team/ours"))
    );
}

#[test]
fn an_oracle_that_failed_warns_with_its_reason_and_never_blocks() {
    let ruleset = registry()
        .ruleset(&[], &[level("sample/kind", Severity::Error, &[])])
        .unwrap();
    let failed: Answers = [(id("sample/kind"), Err("the oracle is down".to_owned()))]
        .into_iter()
        .collect();
    let report = evaluate(&change(), &ruleset, &failed);
    assert_eq!(report.findings[0].severity, Severity::Warn);
    assert_eq!(report.findings[0].message, "not judged: the oracle is down");
    assert!(!report.blocked());
}

#[test]
fn a_rule_that_runs_a_command_finds_what_the_command_found_and_stops_the_merge_when_it_could_not() {
    let rule = declared(
        &["src/**"],
        Demand::Command {
            run: "scripts/judge".to_owned(),
            runs: Runs::AtLanding,
        },
    );
    let mut registry = registry();
    registry.declare(&rule).unwrap();
    let ruleset = registry
        .ruleset(&[], &[level("team/ours", Severity::Error, &[])])
        .unwrap();
    let touching = Change {
        paths: vec!["src/lib.rs".to_owned()],
        ..change()
    };
    assert_eq!(
        ruleset.commands(&touching),
        [(id("team/ours"), "scripts/judge".to_owned(), Runs::AtLanding)]
    );
    assert!(ruleset.commands(&change()).is_empty());
    assert!(
        evaluate(&change(), &ruleset, &Answers::new())
            .findings
            .is_empty()
    );
    let judged = |answer: Option<Result<Answer, String>>| -> Vec<(Severity, String)> {
        let answers: Answers = answer
            .map(|answer| (id("team/ours"), answer))
            .into_iter()
            .collect();
        evaluate(&touching, &ruleset, &answers)
            .findings
            .into_iter()
            .map(|finding| (finding.severity, finding.message))
            .collect()
    };
    let found = Found::author("it does not compile merged".to_owned(), "fix it");
    assert_eq!(
        judged(Some(Ok(Answer::Found(vec![found])))),
        [(Severity::Error, "it does not compile merged".to_owned())]
    );
    assert!(judged(Some(Ok(Answer::Found(Vec::new())))).is_empty());
    assert_eq!(
        judged(Some(Err("it exited with 2".to_owned()))),
        [(
            Severity::Error,
            "`scripts/judge` could not judge this change: it exited with 2".to_owned()
        )]
    );
    assert_eq!(
        judged(None),
        [(
            Severity::Error,
            "`scripts/judge` was not run for this change".to_owned()
        )]
    );
    assert_eq!(
        judged(Some(Ok(Answer::LeftForLanding))),
        [(
            Severity::Warn,
            "not judged here: `scripts/judge` runs only in `mergelint land` and `mergelint can-merge --at land`".to_owned()
        )]
    );
}
