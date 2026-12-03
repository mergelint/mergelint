use mergelint_config::parse;
use mergelint_engine::{Judgment, Plugin, PresetDefinition, Registry, RuleDefinition};
use mergelint_model::{Change, Found, Leeway, Options, Severity, Wanted};
use mergelint_runtime::loosened;

fn nothing(_: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    Vec::new()
}

fn rule(name: &'static str, options: &'static [(&'static str, Leeway)]) -> RuleDefinition {
    RuleDefinition {
        name,
        summary: "A rule.",
        options,
        reads: &[],
        judgment: Judgment::Facts(nothing),
    }
}

fn registry() -> Registry {
    Registry::with([Plugin {
        name: "mergelint",
        rules: vec![
            rule("verdict-covers-head", &[]),
            rule("ci-passes", &[]),
            rule("not-draft", &[]),
            rule("not-held", &[("labels", Leeway::Holds("hold"))]),
            rule(
                "conventional-title",
                &[
                    ("types", Leeway::Lets("feat, fix, docs")),
                    ("scope", Leeway::Allows(true)),
                    ("breaking", Leeway::Allows(true)),
                ],
            ),
            rule("small-change", &[("max_paths", Leeway::AtMost(30))]),
            rule("rules-not-loosened", &[("people", Leeway::Lets(""))]),
        ],
        presets: vec![PresetDefinition {
            name: "recommended",
            levels: &[("mergelint/verdict-covers-head", Severity::Error)],
        }],
    }])
    .unwrap()
}

const BEFORE: &str = r#"extends = ["mergelint/recommended"]
protect = [".github/workflows/**"]

[rules]
"mergelint/ci-passes" = "error"
"mergelint/not-held" = ["error", { labels = "hold" }]

[rule."team/plan"]
summary = "A migration has a plan."
when = { paths = ["db/**"] }
require = { heading = "Plan" }

[checks.test]
run = "cargo test"
when = { paths = ["src/**", "ui/**"] }

[checks.lint]
run = "cargo clippy"

[[verify]]
name = "light"
only = ["docs/**"]
ask = "Read it."

[[verify]]
name = "full"
ask = "Try it."
"#;

fn said(after: &str) -> Vec<String> {
    let before = parse(BEFORE).unwrap();
    let after = parse(after).unwrap();
    loosened(&registry(), Some(&before), Some(&after))
}

fn changed(edits: &[(&str, &str)]) -> String {
    let mut text = BEFORE.to_owned();
    for (from, to) in edits {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        text = text.replace(from, to);
    }
    text
}

#[test]
fn nothing_changed_tightened_or_widened_loosens_nothing() {
    assert!(said(BEFORE).is_empty());
    let tighter = changed(&[
        (
            "\"mergelint/ci-passes\" = \"error\"",
            "\"mergelint/ci-passes\" = \"error\"\n\"mergelint/not-draft\" = \"error\"",
        ),
        (
            "[checks.lint]",
            "[checks.audit]\nrun = \"cargo audit\"\n\n[checks.lint]",
        ),
        (
            "protect = [\".github/workflows/**\"]",
            "protect = [\".github/workflows/**\", \"CODEOWNERS\"]",
        ),
        (
            "when = { paths = [\"src/**\", \"ui/**\"] }",
            "when = { paths = [\"src/**\", \"ui/**\", \"web/**\"] }",
        ),
    ]);
    assert!(said(&tighter).is_empty(), "{:?}", said(&tighter));
    let deeper = format!("{BEFORE}\n[[verify]]\nname = \"deepest\"\nask = \"Everything.\"\n")
        .replace(
            "name = \"full\"\nask = \"Try it.\"",
            "name = \"full\"\nonly = [\"src/**\"]\nask = \"Try it.\"",
        );
    assert!(said(&deeper).is_empty(), "{:?}", said(&deeper));
}

#[test]
fn each_way_of_loosening_the_rules_is_named() {
    let cases: [(&str, &str, &str); 14] = [
        (
            "\"mergelint/ci-passes\" = \"error\"",
            "\"mergelint/ci-passes\" = \"warn\"",
            "it turns mergelint/ci-passes from error to warn",
        ),
        (
            "extends = [\"mergelint/recommended\"]",
            "extends = []",
            "it turns mergelint/verdict-covers-head off, from error",
        ),
        (
            "{ labels = \"hold\" }",
            "{ labels = \"wip\" }",
            "it takes hold out of the option labels of mergelint/not-held",
        ),
        (
            "require = { heading = \"Plan\" }",
            "require = { heading = \"Notes\" }",
            "it changes what team/plan judges",
        ),
        (
            "[checks.lint]\nrun = \"cargo clippy\"\n",
            "",
            "it removes the check lint",
        ),
        (
            "run = \"cargo clippy\"",
            "run = \"true\"",
            "it changes what the check lint runs",
        ),
        (
            "when = { paths = [\"src/**\", \"ui/**\"] }",
            "when = { paths = [\"src/**\"] }",
            "it narrows the paths the check test runs for",
        ),
        (
            "run = \"cargo test\"",
            "run = \"cargo test\"\nreuse = \"paths\"",
            "it lets a pass of the check test hold while its paths are unchanged",
        ),
        (
            "only = [\"docs/**\"]",
            "only = [\"docs/**\", \"src/**\"]",
            "it lets the depth light take paths it did not: src/**",
        ),
        (
            "ask = \"Try it.\"",
            "ask = \"Glance at it.\"",
            "it changes what the depth full asks",
        ),
        (
            "protect = [\".github/workflows/**\"]",
            "",
            "it stops protecting .github/workflows/**",
        ),
        (
            "ask = \"Try it.\"\n",
            "ask = \"Try it.\"\n\n[records]\nwriters = [\"bot\"]\n",
            "it lets bot write records",
        ),
        (
            "ask = \"Try it.\"\n",
            "ask = \"Try it.\"\n\n[forge]\ncommand = \"my-forge\"\n",
            "it changes the forge command",
        ),
        (
            "[[verify]]\nname = \"light\"",
            "[[verify]]\nname = \"none\"\nonly = [\"**/*.lock\"]\n\n[[verify]]\nname = \"light\"",
            "it adds the depth none, lighter than what was asked before",
        ),
    ];
    for (from, to, expected) in cases {
        let lines = said(&changed(&[(from, to)]));
        assert!(
            lines.iter().any(|line| line == expected),
            "{expected}: {lines:?}"
        );
    }
    assert_eq!(
        said(&changed(&[(
            "ask = \"Try it.\"\n",
            "ask = \"Try it.\"\n\n[records]\ncarry = \"same-patch\"\nreverify = \"since-last-verdict\"\n",
        )])),
        [
            "it lets a verdict build on an earlier one",
            "it lets a verdict carry across a rebase"
        ]
    );
    assert_eq!(
        said(&changed(&[(
            "[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read it.\"\n\n",
            "",
        )])),
        ["it removes the depth light"]
    );
}

#[test]
fn an_option_changed_the_strict_way_loosens_nothing_and_one_changed_back_is_named() {
    let looser = parse(
        r#"[rules]
"mergelint/conventional-title" = ["error", { types = "feat, fix" }]
"mergelint/small-change" = "error"
"mergelint/rules-not-loosened" = ["error", { people = "alice, bob" }]
"mergelint/not-held" = "error"
"#,
    )
    .unwrap();
    let stricter = parse(
        r#"[rules]
"mergelint/conventional-title" = ["error", { types = "fix", scope = false, breaking = false }]
"mergelint/small-change" = ["error", { max_paths = 12 }]
"mergelint/rules-not-loosened" = ["error", { people = "Alice" }]
"mergelint/not-held" = ["error", { labels = "HOLD, rebasing" }]
"#,
    )
    .unwrap();
    assert_eq!(
        loosened(&registry(), Some(&looser), Some(&stricter)),
        Vec::<String>::new()
    );
    assert_eq!(
        loosened(&registry(), Some(&stricter), Some(&looser)),
        [
            "it adds feat to the option types of mergelint/conventional-title",
            "it turns the option scope of mergelint/conventional-title from false to true",
            "it turns the option breaking of mergelint/conventional-title from false to true",
            "it takes rebasing out of the option labels of mergelint/not-held",
            "it adds bob to the option people of mergelint/rules-not-loosened",
            "it raises the option max_paths of mergelint/small-change from 12 to 30",
        ]
    );
}

#[test]
fn a_limit_below_zero_counts_as_zero_so_raising_it_to_zero_loosens_nothing() {
    let below =
        parse("[rules]\n\"mergelint/small-change\" = [\"error\", { max_paths = -5 }]\n").unwrap();
    let zero =
        parse("[rules]\n\"mergelint/small-change\" = [\"error\", { max_paths = 0 }]\n").unwrap();
    let one =
        parse("[rules]\n\"mergelint/small-change\" = [\"error\", { max_paths = 1 }]\n").unwrap();
    assert!(loosened(&registry(), Some(&below), Some(&zero)).is_empty());
    assert_eq!(
        loosened(&registry(), Some(&below), Some(&one)),
        ["it raises the option max_paths of mergelint/small-change from 0 to 1"]
    );
}

#[test]
fn removing_mergelint_toml_loosens_everything_and_adding_the_first_one_loosens_nothing() {
    let before = parse(BEFORE).unwrap();
    assert_eq!(
        loosened(&registry(), Some(&before), None),
        ["it removes mergelint.toml"]
    );
    assert!(loosened(&registry(), None, Some(&before)).is_empty());
}

#[test]
fn a_depth_given_a_pattern_it_did_not_have_is_named_even_when_the_pattern_is_narrower() {
    assert_eq!(
        said(&changed(&[(
            "only = [\"docs/**\"]",
            "only = [\"docs/guides/**\"]"
        )])),
        ["it lets the depth light take paths it did not: docs/guides/**"]
    );
}

#[test]
fn reordering_the_depths_rewording_records_and_widening_paths_are_named_too() {
    let depths = "[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read it.\"\n\n[[verify]]\nname = \"full\"\nask = \"Try it.\"\n";
    let swapped = "[[verify]]\nname = \"full\"\nonly = [\"src/**\"]\nask = \"Try it.\"\n\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read it.\"\n";
    let reordered = said(&changed(&[(depths, swapped)]));
    assert!(
        reordered.contains(&"it reorders the depths".to_owned()),
        "{reordered:?}"
    );
    let only_light = said(&changed(&[(
        depths,
        "[[verify]]\nname = \"light\"\nask = \"Read it.\"\n",
    )]));
    assert_eq!(
        only_light,
        [
            "it lets the depth light take every path",
            "it removes the depth full"
        ]
    );
    for (from, to, expected) in [
        (
            "ask = \"Try it.\"\n",
            "ask = \"Try it.\"\n\n[records]\nprefix = \"acme\"\n",
            "it changes the records' prefix from mergelint to acme",
        ),
        (
            "ask = \"Try it.\"\n",
            "ask = \"Try it.\"\n\n[oracle]\nuse = \"jev\"\n",
            "it changes the oracle",
        ),
        (
            "run = \"cargo clippy\"",
            "run = \"cargo clippy\"\nwhen = { paths = [\"src/**\"] }",
            "it narrows the paths the check lint runs for",
        ),
    ] {
        let lines = said(&changed(&[(from, to)]));
        assert!(
            lines.iter().any(|line| line == expected),
            "{expected}: {lines:?}"
        );
    }
}
