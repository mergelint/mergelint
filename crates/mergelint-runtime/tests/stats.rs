use mergelint_model::{Actor, Change, Comment, Moment, Pull, Sha};
use mergelint_ports::{Merged, MergedSource, SourceError};
use mergelint_runtime::{Spread, stats};

fn sha(letter: char) -> String {
    letter.to_string().repeat(40)
}

fn landed(head: char, paths: &[&str], said: &[(String, u32)]) -> Change {
    let comments = said
        .iter()
        .map(|(text, minute)| Comment {
            writer: Actor::Person("octo".to_owned()),
            may_record: true,
            text: text.clone(),
            id: None,
            on: None,
            written: Moment::parse(&format!("2026-11-27T10:{minute:02}:00Z")).ok(),
        })
        .collect();
    Change::assemble(
        Pull {
            head: Sha::parse(&sha(head)).unwrap(),
            opened_by: Actor::Person("octo".to_owned()),
            title: String::new(),
            body: String::new(),
            paths: paths.iter().map(|path| (*path).to_owned()).collect(),
            ci: Vec::new(),
            span: None,
            comments,
        },
        "mergelint",
    )
}

#[derive(Debug)]
struct History;

impl MergedSource for History {
    fn merged(&self, _: usize) -> Result<Vec<Merged>, SourceError> {
        let (b, c) = (sha('b'), sha('c'));
        let first = landed(
            'b',
            &["docs/a.md", "src/x.rs"],
            &[
                (format!("mergelint-checks sha={b} result=pass"), 0),
                (format!("mergelint-verdict sha={b} verdict=FAIL by=v"), 5),
                (
                    format!("mergelint-verdict sha={b} verdict=PASS by=v depth=standard"),
                    20,
                ),
                (format!("mergelint-landed sha={b} as={b}"), 21),
            ],
        );
        let second = landed(
            'c',
            &["docs/a.md"],
            &[
                (
                    format!("mergelint-checks sha={c} result=pass replaces={b}"),
                    0,
                ),
                (format!("mergelint-verdict sha={c} verdict=PASS by=v"), 3),
                (format!("mergelint-landed sha={c} as={c}"), 10),
            ],
        );
        let merged = |reference: &str, change| Merged {
            reference: reference.to_owned(),
            title: format!("title of {reference}"),
            change,
        };
        Ok(vec![
            merged("#2", Ok(first)),
            merged("#1", Ok(second)),
            merged("#0", Err(SourceError("too large".to_owned()))),
        ])
    }
}

#[test]
fn the_last_changes_are_counted_by_how_their_verification_went_and_how_long_it_took() {
    let stats = stats(&History, 3).unwrap();
    assert_eq!((stats.changes.len(), stats.unread), (2, 1));
    assert_eq!((stats.failed_first(), stats.carried()), (1, 1));
    assert_eq!((stats.changes[0].verdicts, stats.changes[0].fails), (2, 1));
    assert_eq!(
        stats.spread(|spans| spans.to_land),
        Some(Spread {
            median: 930,
            longest: 1260,
            of: 2
        })
    );
    assert_eq!(
        stats.spread(|spans| spans.to_verdict),
        Some(Spread {
            median: 690,
            longest: 1200,
            of: 2
        })
    );
    assert_eq!(
        stats.spread(|spans| spans.verdict_to_land),
        Some(Spread {
            median: 240,
            longest: 420,
            of: 2
        })
    );
    assert_eq!(
        stats.depths(),
        [(None, 1), (Some("standard".to_owned()), 1)]
    );
    assert_eq!(stats.hotspots, [("docs/a.md".to_owned(), 2)]);
}
