use mergelint_model::{Actor, Change, Comment, Moment, Pull, Sha};
use mergelint_ports::{Merged, MergedSource, SourceError};
use mergelint_runtime::{CheckCost, Spans, Spread, stats};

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
            proposed: Default::default(),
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
            merged: None,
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
    let stats = stats(&History, 3, false).unwrap();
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

#[derive(Debug)]
struct Listed(Vec<Change>);

impl MergedSource for Listed {
    fn merged(&self, _: usize) -> Result<Vec<Merged>, SourceError> {
        Ok(self
            .0
            .iter()
            .enumerate()
            .map(|(index, change)| Merged {
                reference: format!("#{index}"),
                title: String::new(),
                change: Ok(change.clone()),
                merged: None,
            })
            .collect())
    }
}

#[test]
fn a_file_is_listed_when_two_and_a_quarter_of_the_changes_touch_it_and_ten_at_most() {
    let touching = |paths: &[&str]| landed('b', paths, &[]);
    let mut quarter: Vec<Change> = (0..12).map(|_| touching(&["src/lib.rs"])).collect();
    for (index, change) in quarter.iter_mut().enumerate() {
        if index < 3 {
            change.paths.push("three.md".to_owned());
        }
        if index < 2 {
            change.paths.push("two.md".to_owned());
        }
    }
    let listed = stats(&Listed(quarter), 12, false).unwrap().hotspots;
    assert_eq!(
        listed,
        [("src/lib.rs".to_owned(), 12), ("three.md".to_owned(), 3)]
    );
    let many: Vec<String> = (0..11).map(|index| format!("f{index:02}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let listed = stats(&Listed(vec![touching(&many), touching(&many)]), 2, false)
        .unwrap()
        .hotspots;
    let names: Vec<&str> = listed.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(names, &many[..10]);
}

#[test]
fn only_verdicts_that_verified_count_and_the_newest_passing_one_gives_the_depth() {
    let b = sha('b');
    let change = landed(
        'b',
        &[],
        &[
            (format!("mergelint-checks sha={b} result=pass"), 0),
            (
                format!("mergelint-verdict sha={b} verdict=PASS by=v depth=light"),
                5,
            ),
            (format!("mergelint-verdict sha={b} verdict=not-run by=w"), 6),
            (
                format!("mergelint-verdict sha={b} verdict=cannot-run by=w"),
                7,
            ),
            (
                format!("mergelint-verdict sha={b} verdict=PASS+NOTES by=v depth=full"),
                8,
            ),
            (format!("mergelint-landed sha={b} as={b}"), 9),
        ],
    );
    let stats = stats(&Listed(vec![change]), 1, false).unwrap();
    assert_eq!((stats.changes[0].verdicts, stats.changes[0].fails), (2, 0));
    assert_eq!(stats.changes[0].depth.as_deref(), Some("full"));
    assert_eq!(stats.changes[0].spans.verdict_to_land, Some(60));
}

#[test]
fn a_verdict_carried_across_a_rebase_counts_at_the_head_where_the_repository_lets_it_carry() {
    let (b, c) = (sha('b'), sha('c'));
    let rebased = landed(
        'c',
        &[],
        &[
            (format!("mergelint-checks sha={b} result=pass"), 0),
            (
                format!("mergelint-verdict sha={b} verdict=PASS by=v depth=full"),
                4,
            ),
            (
                format!("mergelint-checks sha={c} result=pass replaces={b}"),
                6,
            ),
            (format!("mergelint-landed sha={c} as={c}"), 7),
        ],
    );
    let carried = stats(&Listed(vec![rebased.clone()]), 1, true).unwrap();
    assert_eq!(carried.changes[0].depth.as_deref(), Some("full"));
    assert_eq!(carried.changes[0].spans.to_verdict, Some(240));
    let kept_apart = stats(&Listed(vec![rebased]), 1, false).unwrap();
    assert_eq!(kept_apart.changes[0].depth, None);
    assert_eq!(kept_apart.carried(), 1);
}

#[test]
fn a_change_with_no_landed_record_has_no_time_to_landing_and_one_with_no_times_has_none() {
    let (b, c) = (sha('b'), sha('c'));
    let unlanded = landed(
        'b',
        &[],
        &[
            (format!("mergelint-checks sha={b} result=pass"), 0),
            (format!("mergelint-verdict sha={b} verdict=PASS by=v"), 4),
        ],
    );
    let mut untimed = landed(
        'c',
        &[],
        &[
            (format!("mergelint-checks sha={c} result=pass"), 0),
            (format!("mergelint-verdict sha={c} verdict=PASS by=v"), 4),
            (format!("mergelint-landed sha={c} as={c}"), 9),
        ],
    );
    for record in &mut untimed.records {
        record.written = None;
    }
    let stats = stats(&Listed(vec![unlanded, untimed]), 2, false).unwrap();
    assert_eq!(stats.changes[0].spans.to_land, None);
    assert_eq!(stats.changes[0].spans.verdict_to_land, None);
    assert_eq!(stats.changes[0].spans.to_verdict, Some(240));
    assert_eq!(stats.changes[1].spans, Spans::default());
    assert_eq!(stats.spread(|spans| spans.to_land), None);
    assert_eq!(
        stats.spread(|spans| spans.to_verdict),
        Some(Spread {
            median: 240,
            longest: 240,
            of: 1
        })
    );
}

#[derive(Debug)]
struct MergedBy(Change, Option<Moment>);

impl MergedSource for MergedBy {
    fn merged(&self, _: usize) -> Result<Vec<Merged>, SourceError> {
        Ok(vec![Merged {
            reference: "#5".to_owned(),
            title: String::new(),
            change: Ok(self.0.clone()),
            merged: self.1,
        }])
    }
}

#[test]
fn a_change_merged_another_way_ends_its_times_where_the_forge_says_it_was_merged() {
    let b = sha('b');
    let change = landed(
        'b',
        &[],
        &[
            (format!("mergelint-checks sha={b} result=pass"), 0),
            (format!("mergelint-verdict sha={b} verdict=PASS by=v"), 4),
        ],
    );
    let merged = Moment::parse("2026-11-27T10:30:00Z").ok();
    let other_way = stats(&MergedBy(change, merged), 1, false).unwrap();
    assert_eq!(
        other_way.changes[0].spans,
        Spans {
            to_land: Some(1800),
            to_verdict: Some(240),
            verdict_to_land: Some(1560),
        }
    );
    let landed_too = landed(
        'b',
        &[],
        &[
            (format!("mergelint-checks sha={b} result=pass"), 0),
            (format!("mergelint-verdict sha={b} verdict=PASS by=v"), 4),
            (format!("mergelint-landed sha={b} as={b}"), 9),
        ],
    );
    let by_land = stats(&MergedBy(landed_too, merged), 1, false).unwrap();
    assert_eq!(by_land.changes[0].spans.to_land, Some(540));
}

#[test]
fn each_check_is_counted_by_its_runs_the_time_they_took_and_the_changes_it_failed_on() {
    let heads = "0123456789a";
    let changes: Vec<Change> = heads
        .chars()
        .enumerate()
        .map(|(index, head)| {
            let at = sha(head);
            let mut said = vec![(
                format!(
                    "mergelint-checks sha={at} result=pass check=lint ms={}",
                    10 * (index + 1)
                ),
                0,
            )];
            if index == 0 {
                said.push((
                    format!("mergelint-checks sha={at} result=pass check=test ms=100"),
                    1,
                ));
            }
            if index == 1 {
                said.push((
                    format!("mergelint-checks sha={at} result=fail check=test ms=300"),
                    1,
                ));
                said.push((
                    format!("mergelint-checks sha={at} result=fail check=test ms=200"),
                    2,
                ));
                said.push((
                    format!("mergelint-checks sha={at} result=pass check=test"),
                    3,
                ));
            }
            if index == 2 {
                said.push((
                    format!(
                        "mergelint-verdict sha={at} verdict=PASS by=v after={}",
                        sha('f')
                    ),
                    4,
                ));
                said.push((format!("mergelint-verdict sha={at} verdict=PASS by=v"), 5));
            }
            landed(head, &["src/lib.rs"], &said)
        })
        .collect();
    let stats = stats(&Listed(changes), 30, false).unwrap();
    let cost =
        |name: &str, runs, total, median, ninetieth, slowest, failed, changes_failed| CheckCost {
            name: name.to_owned(),
            runs,
            total,
            median,
            ninetieth,
            slowest,
            failed,
            changes_failed,
        };
    assert_eq!(
        stats.checks,
        [
            cost("lint", 11, 660, 60, 100, 110, 0, 0),
            cost("test", 3, 600, 200, 300, 300, 2, 1),
        ]
    );
    assert_eq!(
        stats
            .checks
            .iter()
            .map(CheckCost::unproven)
            .collect::<Vec<_>>(),
        [true, false]
    );
    assert_eq!((stats.built_on, stats.verdicts()), (1, 2));
}
