use mergelint_engine::wanted;
use mergelint_model::Depth;

fn depth(name: &str, only: &[&str]) -> Depth {
    Depth {
        name: name.to_owned(),
        only: only.iter().map(|pattern| (*pattern).to_owned()).collect(),
        ask: Some(format!("what {name} asks")),
    }
}

fn paths(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn each_path_gets_the_first_depth_that_takes_it_and_the_change_the_deepest_of_those() {
    let depths = [
        depth("none", &["**/*.lock"]),
        depth("light", &["docs/**", "**/*.md"]),
        depth("standard", &["src/**"]),
        depth("full", &[]),
    ];
    let cases: [(&[&str], Option<&str>); 11] = [
        (&["Cargo.lock"], Some("none")),
        (&["Cargo.lock", "web/yarn.lock"], Some("none")),
        (&["docs/commands.md"], Some("light")),
        (&["README.md", "Cargo.lock"], Some("light")),
        (&["docs/commands.md", "src/lib.rs"], Some("standard")),
        (&["src/lib.rs", "Cargo.lock"], Some("standard")),
        (&["src/lib.rs"], Some("standard")),
        (&["docs/commands.md", "build.rs"], Some("full")),
        (&["build.rs"], Some("full")),
        (&[], Some("full")),
        (&["docs"], Some("light")),
    ];
    for (changed, expected) in cases {
        let got = wanted(&depths, &[], &paths(changed));
        assert_eq!(got.depth.as_deref(), expected, "{changed:?}");
        assert_eq!(
            got.ask,
            expected.map(|name| format!("what {name} asks")),
            "{changed:?}"
        );
    }
}

#[test]
fn where_deeper_depths_repeat_the_lighter_ones_patterns_a_change_gets_the_first_that_takes_it_all()
{
    let depths = [
        depth("none", &["**/*.lock"]),
        depth("light", &["docs/**", "**/*.lock"]),
        depth("standard", &["src/**", "docs/**", "**/*.lock"]),
        depth("full", &[]),
    ];
    let cases: [(&[&str], Option<&str>); 6] = [
        (&["Cargo.lock"], Some("none")),
        (&["docs/a.md", "Cargo.lock"], Some("light")),
        (&["docs/a.md"], Some("light")),
        (&["src/lib.rs", "docs/a.md"], Some("standard")),
        (&["src/lib.rs", "Cargo.lock"], Some("standard")),
        (&["src/lib.rs", "build.rs"], Some("full")),
    ];
    for (changed, expected) in cases {
        assert_eq!(
            wanted(&depths, &[], &paths(changed)).depth.as_deref(),
            expected,
            "{changed:?}"
        );
    }
}

#[test]
fn a_change_with_a_path_no_depth_takes_is_asked_for_everything() {
    let depths = [depth("light", &["docs/**"])];
    for changed in [&["src/lib.rs"][..], &["docs/a.md", "src/lib.rs"], &[]] {
        let got = wanted(&depths, &[], &paths(changed));
        assert_eq!((got.depth, got.ask), (None, None), "{changed:?}");
    }
    assert_eq!(wanted(&[], &[], &paths(&["docs/a.md"])).depth, None);
}

#[test]
fn a_depth_is_covered_by_itself_the_depths_after_it_and_a_verdict_that_names_none() {
    let depths = [
        depth("none", &["**/*.lock"]),
        depth("light", &["docs/**"]),
        depth("full", &[]),
    ];
    let light = wanted(&depths, &[], &paths(&["docs/a.md"]));
    let covers: Vec<bool> = [
        Some("none"),
        Some("light"),
        Some("full"),
        Some("gone"),
        None,
    ]
    .into_iter()
    .map(|recorded| light.covered_at(recorded))
    .collect();
    assert_eq!(covers, [false, true, true, false, true]);
    assert!(light.needs_verdict());
    assert!(!wanted(&depths, &[], &paths(&["Cargo.lock"])).needs_verdict());
    let everything = wanted(&depths[..2], &[], &paths(&["src/lib.rs"]));
    assert!(everything.needs_verdict());
    assert!(!everything.covered_at(Some("light")));
    assert!(everything.covered_at(None));
}

#[test]
fn a_change_touching_a_protected_path_gets_the_depth_that_takes_everything() {
    let depths = [
        depth("none", &["*.toml", "**/*.lock"]),
        depth("light", &["docs/**", ".github/**"]),
        depth("full", &[]),
    ];
    let protected = paths(&["mergelint.toml", ".github/workflows/**"]);
    let cases: [(&[&str], Option<&str>, Option<&str>); 5] = [
        (&["mergelint.toml"], Some("none"), Some("full")),
        (&["Cargo.lock"], Some("none"), Some("none")),
        (
            &["docs/guide.md", ".github/workflows/release.yml"],
            Some("light"),
            Some("full"),
        ),
        (&[".github/CODEOWNERS"], Some("light"), Some("light")),
        (
            &["src/lib.rs", "mergelint.toml"],
            Some("full"),
            Some("full"),
        ),
    ];
    for (changed, unprotected, guarded) in cases {
        assert_eq!(
            wanted(&depths, &[], &paths(changed)).depth.as_deref(),
            unprotected,
            "{changed:?}"
        );
        let got = wanted(&depths, &protected, &paths(changed));
        assert_eq!(got.depth.as_deref(), guarded, "{changed:?}");
        if guarded == Some("full") {
            assert_eq!(got.ask.as_deref(), Some("what full asks"));
        }
    }
    let no_depth_takes_everything = [depth("light", &["docs/**", "*.toml"])];
    let guarded = wanted(
        &no_depth_takes_everything,
        &protected,
        &paths(&["mergelint.toml"]),
    );
    assert!(guarded.needs_verdict());
    assert_eq!(guarded.depth, None);
}
