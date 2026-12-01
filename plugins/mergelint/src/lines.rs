use crate::approvers;
use mergelint_engine::{approved, either};
use mergelint_model::{Change, Found, Options, Wanted};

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

pub fn tests_not_skipped(change: &Change, options: &Options, _: &Wanted) -> Vec<Found> {
    let people = approvers(options);
    if approved(change, &people) {
        return Vec::new();
    }
    let (otherwise, unread_then) = match people.as_slice() {
        [] => (
            "; skipping a test is a person's decision, so otherwise a person merges the change on the forge".to_owned(),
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
                "the lines the change adds are not known, so neither is whether it keeps a test from running: {reason}; {unread_then}"
            ))];
        }
        Some(Ok(files)) => files,
    };
    let mut found = Vec::new();
    let read = || files.iter().filter(|file| !file.left_out);
    let mut kept: Vec<&str> = read()
        .flat_map(|file| {
            file.removed
                .iter()
                .filter(|line| skips(file.extension(), line))
                .map(|line| line.trim())
        })
        .collect();
    let mut skipping = Vec::new();
    for file in read() {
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
    if !skipping.is_empty() {
        found.push(Found::author(
            format!(
                "the change keeps tests from running: {}",
                skipping.join("; ")
            ),
            &format!("take out what keeps them from running{otherwise}"),
        ));
    }
    let unread: Vec<&str> = files
        .iter()
        .filter(|file| file.left_out && known(file.extension()))
        .map(|file| file.path.as_str())
        .collect();
    if !unread.is_empty() {
        found.push(Found::nobody(format!(
            "the forge left out the lines of {}, so whether they keep a test from running is not known; {unread_then}",
            unread.join(", ")
        )));
    }
    found
}
