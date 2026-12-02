use crate::approvers;
use mergelint_engine::{approved, either};
use mergelint_model::{Change, FileLines, Found, Options, Wanted};

const SHOWN_AT_MOST: usize = 80;

const SCRIPTS: [&str; 8] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"];

fn known(extension: &str) -> bool {
    matches!(extension, "rs" | "py" | "go" | "swift") || SCRIPTS.contains(&extension)
}

fn named(line: &str, names: &[&str]) -> bool {
    names.iter().any(|name| {
        line.strip_prefix(name)
            .is_some_and(|rest| !rest.starts_with(identifier))
    })
}

fn identifier(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

fn skips(extension: &str, line: &str) -> bool {
    let line = line.trim_start();
    let begins = |markers: &[&str]| markers.iter().any(|marker| line.starts_with(marker));
    match extension {
        "rs" => begins(&["#[ignore"]),
        "py" => {
            named(line, &["@pytest.mark.skip", "@unittest.skip"])
                || begins(&["pytest.skip(", "self.skipTest("])
        }
        "go" => begins(&["t.Skip", "b.Skip", "f.Skip"]),
        "swift" => begins(&["throw XCTSkip("]) || swift_disabled(line),
        script if SCRIPTS.contains(&script) => script_skips(line),
        _ => false,
    }
}

fn swift_disabled(line: &str) -> bool {
    let line = unquoted(line);
    named(&line, &["@Test", "@Suite"])
        && line.match_indices(".disabled").any(|(at, trait_name)| {
            let rest = &line[at + trait_name.len()..];
            if rest.starts_with(identifier) {
                return false;
            }
            let after = match rest.strip_prefix('(') {
                Some(given) if named(given.trim_start(), &["if"]) => return false,
                Some(given) => closing(given).map_or("", |end| &given[end + 1..]),
                None => rest,
            };
            !after.trim_start().starts_with('{')
        })
}

fn unquoted(line: &str) -> String {
    let mut kept = String::with_capacity(line.len());
    let mut quoted = false;
    let mut escaped = false;
    for letter in line.chars() {
        let blanked = quoted && (escaped || letter != '"');
        escaped = blanked && !escaped && letter == '\\';
        if letter == '"' && !blanked {
            quoted = !quoted;
        }
        if blanked {
            kept.extend(std::iter::repeat_n(' ', letter.len_utf8()));
        } else {
            kept.push(letter);
        }
    }
    kept
}

fn closing(given: &str) -> Option<usize> {
    let mut depth = 0_usize;
    for (at, letter) in given.char_indices() {
        match letter {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

fn script_skips(line: &str) -> bool {
    let modified = ["it", "test", "describe", "context", "suite"]
        .iter()
        .any(|name| {
            ["skip", "only"].iter().any(|modifier| {
                line.strip_prefix(name)
                    .and_then(|rest| rest.strip_prefix('.'))
                    .and_then(|rest| rest.strip_prefix(modifier))
                    .is_some_and(|rest| rest.starts_with(['(', '.', '`']))
            })
        });
    let renamed = [
        "xit",
        "xtest",
        "xdescribe",
        "xcontext",
        "fit",
        "fdescribe",
        "fcontext",
    ]
    .iter()
    .any(|name| {
        line.strip_prefix(name)
            .is_some_and(|rest| rest.starts_with('('))
    });
    modified || renamed
}

fn shown(line: &str) -> String {
    let line = line.trim();
    match line.char_indices().nth(SHOWN_AT_MOST) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.to_owned(),
    }
}

struct Weakening {
    does: &'static str,
    they_do: &'static str,
    deciding: &'static str,
    undo: &'static str,
}

const SKIPPING: Weakening = Weakening {
    does: "keeps a test from running",
    they_do: "keep a test from running",
    deciding: "skipping a test",
    undo: "take out what keeps them from running",
};

const REMOVING: Weakening = Weakening {
    does: "takes a test away",
    they_do: "take a test away",
    deciding: "taking a test away",
    undo: "put the tests back",
};

const SILENCING: Weakening = Weakening {
    does: "silences a linter",
    they_do: "silence a linter",
    deciding: "silencing a linter",
    undo: "take it out and fix what the linter found",
};

fn weakened(
    change: &Change,
    options: &Options,
    weakening: &Weakening,
    found_in: impl FnOnce(&[&FileLines]) -> Option<String>,
) -> Vec<Found> {
    let people = approvers(options);
    if approved(change, &people) {
        return Vec::new();
    }
    let (decided, unread_then) = match people.as_slice() {
        [] => (
            "mergelint does not land the change, and a person merges it on the forge".to_owned(),
            "a person reads them and merges the change on the forge".to_owned(),
        ),
        people => (
            format!(
                "mergelint lands the change only once {} approves it on the forge at {}, and otherwise a person merges it there",
                either(people),
                change.head
            ),
            format!(
                "mergelint lands the change once {} approves it on the forge at {}",
                either(people),
                change.head
            ),
        ),
    };
    let files = match &change.lines {
        None => return Vec::new(),
        Some(Err(reason)) => {
            return vec![Found::nobody(format!(
                "the lines the change adds and removes are not known, so neither is whether it {}: {reason}; {unread_then}",
                weakening.does
            ))];
        }
        Some(Ok(files)) => files,
    };
    let read: Vec<&FileLines> = files.iter().filter(|file| !file.left_out).collect();
    let unread: Vec<&str> = files
        .iter()
        .filter(|file| file.left_out && known(file.extension()))
        .map(|file| file.path.as_str())
        .collect();
    let mut found: Vec<Found> = if !unread.is_empty() {
        Vec::new()
    } else {
        found_in(&read)
            .map(|message| {
                Found::nobody(format!(
                    "{message}; {} is a person's decision, so {decided}; if that was not meant, {}",
                    weakening.deciding, weakening.undo
                ))
            })
            .into_iter()
            .collect()
    };
    if !unread.is_empty() {
        found.push(Found::nobody(format!(
            "the forge left out the lines of {}, so whether they {} is not known; {unread_then}",
            unread.join(", "),
            weakening.they_do
        )));
    }
    found
}

fn brought(files: &[&FileLines], matches: fn(&str, &str) -> bool) -> Vec<String> {
    let mut kept: Vec<&str> = files
        .iter()
        .flat_map(|file| {
            file.removed
                .iter()
                .filter(|line| matches(file.extension(), line))
                .map(|line| line.trim())
        })
        .collect();
    let mut brought = Vec::new();
    for file in files {
        for line in file
            .added
            .iter()
            .filter(|line| matches(file.extension(), line))
        {
            match kept.iter().position(|was| *was == line.trim()) {
                Some(at) => {
                    kept.swap_remove(at);
                }
                None => brought.push(format!("{} adds `{}`", file.path, shown(line))),
            }
        }
    }
    brought
}

pub fn tests_not_skipped(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    weakened(change, options, &SKIPPING, |files| {
        let skipping = brought(files, skips);
        (!skipping.is_empty()).then(|| {
            format!(
                "the change keeps tests from running: {}",
                skipping.join("; ")
            )
        })
    })
}

const RUNNING: [&str; 4] = ["each", "concurrent", "sequential", "for"];

fn runs_as_a_test(mut rest: &str) -> bool {
    loop {
        if rest.starts_with(['(', '`']) {
            return true;
        }
        let Some(chained) = rest.strip_prefix('.') else {
            return false;
        };
        let part_ends = chained
            .find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_')
            .unwrap_or(chained.len());
        if !RUNNING.contains(&&chained[..part_ends]) {
            return false;
        }
        rest = &chained[part_ends..];
    }
}

fn defines_test(extension: &str, line: &str) -> bool {
    let line = line.trim_start();
    let begins = |markers: &[&str]| markers.iter().any(|marker| line.starts_with(marker));
    match extension {
        "rs" => begins(&["#[test]", "#[tokio::test"]),
        "py" => begins(&["def test", "async def test"]),
        "go" => begins(&["func Test"]),
        "swift" => named(line, &["@Test"]) || begins(&["func test"]),
        script if SCRIPTS.contains(&script) => ["it", "test"]
            .iter()
            .any(|name| line.strip_prefix(name).is_some_and(runs_as_a_test)),
        _ => false,
    }
}

pub fn tests_not_removed(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    weakened(change, options, &REMOVING, |files| {
        let counted = |lines: &[String], extension: &str| {
            lines
                .iter()
                .filter(|line| defines_test(extension, line))
                .count()
        };
        let mut added = 0;
        let mut removed = 0;
        let mut losing = Vec::new();
        for file in files {
            let more = counted(&file.added, file.extension());
            let fewer = counted(&file.removed, file.extension());
            if fewer > more {
                losing.push(file.path.as_str());
            }
            added += more;
            removed += fewer;
        }
        (removed > added).then(|| {
            format!(
                "the change takes away {} and adds {added}: fewer in {}",
                tests(removed),
                losing.join(", ")
            )
        })
    })
}

fn tests(count: usize) -> String {
    match count {
        1 => "1 test".to_owned(),
        more => format!("{more} tests"),
    }
}

const SCRIPT_SILENCERS: [&str; 6] = [
    "eslint-disable",
    "@ts-ignore",
    "@ts-expect-error",
    "@ts-nocheck",
    "biome-ignore",
    "oxlint-disable",
];

fn silences(extension: &str, line: &str) -> bool {
    let commented = |opening: &str, markers: &[&str]| {
        line.find(opening).is_some_and(|at| {
            let comment = line[at..].to_lowercase();
            markers.iter().any(|marker| comment.contains(marker))
        })
    };
    match extension {
        "rs" => ["#[allow(", "#![allow(", "#[expect(", "#![expect("]
            .iter()
            .any(|marker| line.trim_start().starts_with(marker)),
        "py" => line.find('#').is_some_and(|at| {
            let comment = line[at..].to_lowercase().replace(": ", ":");
            ["noqa", "type:ignore", "pylint:disable", "pyright:ignore"]
                .iter()
                .any(|marker| comment.contains(marker))
        }),
        "go" => line.contains("//nolint"),
        "swift" => {
            commented("//", &["swiftlint:disable"]) || commented("/*", &["swiftlint:disable"])
        }
        script if SCRIPTS.contains(&script) => {
            commented("//", &SCRIPT_SILENCERS) || commented("/*", &SCRIPT_SILENCERS)
        }
        _ => false,
    }
}

pub fn lints_not_silenced(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    weakened(change, options, &SILENCING, |files| {
        let silencing = brought(files, silences);
        (!silencing.is_empty())
            .then(|| format!("the change silences linters: {}", silencing.join("; ")))
    })
}
