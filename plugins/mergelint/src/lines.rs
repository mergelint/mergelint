use crate::approvers;
use mergelint_engine::{approved, either};
use mergelint_model::{Change, FileLines, Found, Options, Wanted};

const SHOWN_AT_MOST: usize = 80;

const SCRIPTS: [&str; 8] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"];

fn known(extension: &str) -> bool {
    matches!(extension, "rs" | "py" | "go") || SCRIPTS.contains(&extension)
}

fn skips(extension: &str, line: &str) -> bool {
    let line = line.trim_start();
    let begins = |markers: &[&str]| markers.iter().any(|marker| line.starts_with(marker));
    match extension {
        "rs" => begins(&["#[ignore"]),
        "py" => begins(&[
            "@pytest.mark.skip",
            "@unittest.skip",
            "pytest.skip(",
            "self.skipTest(",
        ]),
        "go" => begins(&["t.Skip", "b.Skip", "f.Skip"]),
        script if SCRIPTS.contains(&script) => script_skips(line),
        _ => false,
    }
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
    let (otherwise, unread_then) = match people.as_slice() {
        [] => (
            format!(
                "; {} is a person's decision, so otherwise a person merges the change on the forge",
                weakening.deciding
            ),
            "a person reads them and merges the change on the forge".to_owned(),
        ),
        people => (
            format!(
                ", or have {} approve the change on the forge at {}",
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
            .map(|message| Found::author(message, &format!("{}{otherwise}", weakening.undo)))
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

pub fn tests_not_skipped(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    weakened(change, options, &SKIPPING, |files| {
        let mut kept: Vec<&str> = files
            .iter()
            .flat_map(|file| {
                file.removed
                    .iter()
                    .filter(|line| skips(file.extension(), line))
                    .map(|line| line.trim())
            })
            .collect();
        let mut skipping = Vec::new();
        for file in files {
            for line in file
                .added
                .iter()
                .filter(|line| skips(file.extension(), line))
            {
                match kept.iter().position(|was| *was == line.trim()) {
                    Some(at) => {
                        kept.swap_remove(at);
                    }
                    None => skipping.push(format!("{} adds `{}`", file.path, shown(line))),
                }
            }
        }
        (!skipping.is_empty()).then(|| {
            format!(
                "the change keeps tests from running: {}",
                skipping.join("; ")
            )
        })
    })
}

fn defines_test(extension: &str, line: &str) -> bool {
    let line = line.trim_start();
    let begins = |markers: &[&str]| markers.iter().any(|marker| line.starts_with(marker));
    match extension {
        "rs" => {
            line.strip_prefix("#[test]").is_some_and(|rest| {
                rest.is_empty()
                    || rest.starts_with(|next: char| next.is_whitespace() || next == '#')
            }) || begins(&["#[tokio::test"])
        }
        "py" => begins(&["def test", "async def test"]),
        "go" => begins(&["func Test"]),
        script if SCRIPTS.contains(&script) => {
            ["it", "test"].iter().any(|name| {
                line.strip_prefix(name).is_some_and(|rest| {
                    rest.starts_with('(')
                        || [
                            "each",
                            "skip",
                            "only",
                            "concurrent",
                            "failing",
                            "fails",
                            "sequential",
                            "for",
                            "skipIf",
                            "runIf",
                        ]
                        .iter()
                        .any(|kind| {
                            rest.strip_prefix('.')
                                .and_then(|rest| rest.strip_prefix(kind))
                                .is_some_and(|rest| rest.starts_with(['(', '.', '`']))
                        })
                })
            }) || begins(&["xit(", "xtest(", "fit("])
        }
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
