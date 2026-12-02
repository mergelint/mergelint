mod actor;
mod change;
mod judgment;
mod lines;
mod message;
mod moment;
mod record;
mod rule;
mod sha;

pub use actor::*;
pub use change::*;
pub use judgment::*;
pub use lines::*;
pub use message::*;
pub use moment::*;
pub use record::*;
pub use rule::*;
pub use sha::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hunks_of_a_diff_give_the_lines_added_and_removed_as_they_read() {
        let lines = FileLines::from_hunks(
            "src/list.rs",
            "@@ -1,4 +1,4 @@\n fn list() {\n-    #[ignore]\n+    // kept\n+++ not a header here\n--- nor here\n }\n\\ No newline at end of file\n@@ -9 +9 @@\n-old\n+new",
        );
        assert_eq!(lines.added, ["    // kept", "++ not a header here", "new"]);
        assert_eq!(lines.removed, ["    #[ignore]", "-- nor here", "old"]);
        assert!(!lines.left_out);
        assert_eq!(lines.extension(), "rs");
        assert!(FileLines::left_out("ui/list.test.tsx").left_out);
        assert_eq!(FileLines::left_out("ui/list.test.tsx").extension(), "tsx");
        assert_eq!(FileLines::left_out("Makefile").extension(), "");
        assert_eq!(FileLines::left_out("a.d/Makefile").extension(), "");
    }

    #[test]
    fn a_message_is_a_title_on_its_first_line_and_a_body_after_it() {
        let read = |text: &str| Message::parse(text).map(|message| (message.title, message.body));
        for (text, title, body) in [
            ("fix: stop it", "fix: stop it", ""),
            ("fix: stop it\n", "fix: stop it", ""),
            (
                "fix: stop it\n\nIt flickered.\n\nTeam-Scope: list\n",
                "fix: stop it",
                "It flickered.\n\nTeam-Scope: list",
            ),
            (
                "  fix: stop it  \nIt flickered.",
                "fix: stop it",
                "It flickered.",
            ),
            (
                "fix: stop it\r\n\r\n  indented\r\nTeam-Scope: list\r\n",
                "fix: stop it",
                "  indented\nTeam-Scope: list",
            ),
        ] {
            assert_eq!(
                read(text),
                Ok((title.to_owned(), body.to_owned())),
                "{text:?}"
            );
        }
        for empty in ["", "\n", "   \nIt flickered.", "\n\nfix: stop it"] {
            assert_eq!(
                read(empty),
                Err("its first line, the title, is empty".to_owned()),
                "{empty:?}"
            );
        }
    }

    #[test]
    fn a_sha_is_a_full_lowercase_hash() {
        let sha1 = "a".repeat(40);
        let sha256 = "0123456789abcdef".repeat(4);
        assert_eq!(Sha::parse(&sha1).unwrap().as_str(), sha1);
        assert!(Sha::parse(&sha256).is_ok());
        for refused in [
            "",
            "abc1234",
            &"A".repeat(40),
            &"g".repeat(40),
            &"a".repeat(41),
        ] {
            assert_eq!(Sha::parse(refused), Err(InvalidSha(refused.to_owned())));
        }
    }

    #[test]
    fn a_rule_id_is_a_plugin_and_a_name() {
        let id = RuleId::parse("pstack/author-not-verifier").unwrap();
        assert_eq!((id.plugin(), id.name()), ("pstack", "author-not-verifier"));
        assert_eq!(id.to_string(), "pstack/author-not-verifier");
        for refused in [
            "",
            "pstack",
            "/name",
            "pstack/",
            "Pstack/name",
            "a/b/c",
            "a/-b",
            "a/b--c",
            "a/b_c",
        ] {
            assert!(RuleId::parse(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_likelihood_is_a_probability_and_only_its_ends_decide() {
        let at = |probability: f64| Likelihood::from_probability(probability).unwrap();
        assert!(at(0.7).holds() && at(1.0).holds() && !at(0.699).holds());
        assert!(at(0.3).fails() && at(0.0).fails() && !at(0.301).fails());
        assert_eq!(at(0.98).to_string(), "0.980");
        assert_eq!(at(1.0).to_string(), "1.000");
        for refused in [-0.1, 1.1, f64::NAN] {
            assert!(Likelihood::from_probability(refused).is_err());
        }
    }

    fn person(name: &str) -> Actor {
        Actor::Person(name.to_owned())
    }

    fn parsed(line: &str) -> Option<Result<Record, InvalidRecord>> {
        Record::parse(line, "mergelint", &person("octo"))
    }

    #[test]
    fn a_record_is_a_kind_a_full_hash_and_who_it_is_by() {
        let sha = "b".repeat(40);
        let verdict = parsed(&format!(
            "mergelint-verdict sha={sha} verdict=PASS+NOTES by=verifier evidence=notes.md"
        ));
        assert_eq!(
            verdict,
            Some(Ok(Record {
                kind: RecordKind::Verdict(Verdict::PassWithNotes),
                sha: Sha::parse(&sha).unwrap(),
                by: Actor::Agent("verifier".to_owned()),
                account: person("octo"),
                comment: None,
                written: None,
                scope: Scope::default(),
                fields: [
                    ("by", "verifier"),
                    ("evidence", "notes.md"),
                    ("sha", sha.as_str()),
                    ("verdict", "PASS+NOTES"),
                ]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
            }))
        );
        let kinds = [
            ("submit", RecordKind::Submitted),
            ("verify-start", RecordKind::VerifyStarted { from: None }),
            ("checks result=pass", RecordKind::Checks { passed: true }),
            ("checks result=fail", RecordKind::Checks { passed: false }),
            (
                "verdict verdict=cannot-run",
                RecordKind::Verdict(Verdict::CannotRun),
            ),
        ];
        for (words, kind) in kinds {
            let (name, rest) = words.split_once(' ').unwrap_or((words, ""));
            let record = parsed(format!("mergelint-{name} sha={sha} {rest}").trim_end());
            let record = record.unwrap_or_else(|| panic!("{words}"));
            let record = record.unwrap_or_else(|invalid| panic!("{invalid}"));
            assert_eq!((record.kind, record.by), (kind, person("octo")));
        }
    }

    #[test]
    fn a_composed_record_reads_back_as_what_was_composed() {
        let sha = Sha::parse(&"c".repeat(40)).unwrap();
        let kinds = [
            RecordKind::Submitted,
            RecordKind::VerifyStarted { from: None },
            RecordKind::VerifyStarted {
                from: Some("verifier-a".to_owned()),
            },
            RecordKind::Checks { passed: true },
            RecordKind::Checks { passed: false },
            RecordKind::Verdict(Verdict::Pass),
            RecordKind::Verdict(Verdict::PassWithNotes),
            RecordKind::Verdict(Verdict::Fail),
            RecordKind::Verdict(Verdict::CannotRun),
            RecordKind::Verdict(Verdict::NotRun),
            RecordKind::Landed {
                landed_as: Sha::parse(&"e".repeat(40)).unwrap(),
            },
        ];
        let base = Sha::parse(&"a".repeat(40)).unwrap();
        let scopes = [
            Scope::default(),
            Scope {
                since: Some(base.clone()),
                ..Scope::default()
            },
            Scope {
                depth: Some("light".to_owned()),
                ..Scope::default()
            },
            Scope {
                since: Some(base.clone()),
                depth: Some("full-and-slow".to_owned()),
                after: Some(base.clone()),
                replaces: Some(base.clone()),
                check: None,
                took: None,
            },
        ];
        for kind in kinds {
            for by in [None, Some("verifier")] {
                for scope in &scopes {
                    let line = Record::compose("acme", &kind, &sha, by, scope);
                    let read = Record::parse(&line, "acme", &person("octo"))
                        .unwrap()
                        .unwrap();
                    let expected = by.map_or(person("octo"), |name| Actor::Agent(name.to_owned()));
                    assert_eq!(
                        (read.kind, read.sha, read.by, &read.scope),
                        (kind.clone(), sha.clone(), expected, scope)
                    );
                }
            }
        }
        assert_eq!(
            Record::compose(
                "mergelint",
                &RecordKind::Checks { passed: true },
                &sha,
                None,
                &Scope::default()
            ),
            format!("mergelint-checks sha={sha} result=pass")
        );
        assert_eq!(
            Record::compose(
                "mergelint",
                &RecordKind::VerifyStarted {
                    from: Some("verifier-a".to_owned())
                },
                &sha,
                Some("verifier-b"),
                &Scope::default()
            ),
            format!("mergelint-verify-start sha={sha} by=verifier-b from=verifier-a")
        );
        assert_eq!(
            Record::compose(
                "mergelint",
                &RecordKind::Verdict(Verdict::Pass),
                &sha,
                Some("verifier"),
                &scopes[3]
            ),
            format!(
                "mergelint-verdict sha={sha} verdict=PASS by=verifier since={base} depth=full-and-slow after={base} replaces={base}"
            )
        );
    }

    #[test]
    fn a_checks_record_says_how_many_milliseconds_its_checks_took_and_no_other_record_may() {
        let sha = Sha::parse(&"b".repeat(40)).unwrap();
        let timed = Scope {
            check: Some("test".to_owned()),
            took: Some(184_250),
            ..Scope::default()
        };
        let line = Record::compose(
            "mergelint",
            &RecordKind::Checks { passed: false },
            &sha,
            None,
            &timed,
        );
        assert_eq!(
            line,
            format!("mergelint-checks sha={sha} result=fail check=test ms=184250")
        );
        assert_eq!(parsed(&line).unwrap().unwrap().scope, timed);
        for (line, problem) in [
            (
                format!("mergelint-checks sha={sha} result=pass ms=1.5"),
                "ms=1.5 is not a whole number of milliseconds",
            ),
            (
                format!("mergelint-checks sha={sha} result=pass ms=-3"),
                "ms=-3 is not a whole number of milliseconds",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS ms=10"),
                "ms= belongs on a checks record",
            ),
        ] {
            let invalid = parsed(&line).unwrap().unwrap_err();
            assert!(invalid.0.starts_with(problem), "{invalid}");
        }
    }

    #[test]
    fn an_agents_name_is_letters_digits_hyphens_underscores_and_dots() {
        for name in ["verifier", "codex-2", "claude_opus.1", "A"] {
            assert!(is_agent_name(name), "{name}");
        }
        for name in ["", "two words", "a=b", "who?", "名前"] {
            assert!(!is_agent_name(name), "{name}");
        }
    }

    #[test]
    fn a_line_that_is_not_a_record_is_left_alone() {
        for line in [
            "",
            "Looks good to me.",
            "mergelint-style is nice",
            "other-verdict sha=x",
        ] {
            assert_eq!(parsed(line), None, "{line}");
        }
    }

    #[test]
    fn a_record_that_does_not_hold_together_says_why() {
        let sha = "b".repeat(40);
        let cases = [
            (
                "mergelint-verdict verdict=PASS".to_owned(),
                "sha is missing",
            ),
            (
                "mergelint-verdict sha=abc1234 verdict=PASS".to_owned(),
                "not a full lowercase commit hash",
            ),
            (format!("mergelint-verdict sha={sha}"), "verdict is missing"),
            (
                format!("mergelint-verdict sha={sha} verdict=pass"),
                "verdict=pass is not a verdict",
            ),
            (
                format!("mergelint-checks sha={sha} result=ok"),
                "result=ok is not pass or fail",
            ),
            (
                format!("mergelint-submit sha={sha} sha={sha}"),
                "sha is given twice",
            ),
            (
                format!("mergelint-checks sha={sha} result=pass since=abc1234"),
                "since is not a full lowercase commit hash",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS depth=Light"),
                "depth=Light is not lowercase words joined by hyphens",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS after=HEAD~2"),
                "after is not a full lowercase commit hash",
            ),
            (
                format!("mergelint-checks sha={sha} result=pass replaces=HEAD~1"),
                "replaces is not a full lowercase commit hash",
            ),
            (
                format!("mergelint-verdict sha={sha} verdict=PASS by=a/b"),
                "by=a/b is not a name of letters, digits, hyphens, underscores and dots",
            ),
            (
                format!("mergelint-verify-start sha={sha} by=b from=a/b"),
                "from=a/b is not a name of letters, digits, hyphens, underscores and dots",
            ),
            (
                format!("mergelint-submit sha={sha}  by=worker"),
                "\"\" is not key=value",
            ),
            (
                format!("mergelint-submit sha={sha} by="),
                "\"by=\" is not key=value",
            ),
            (
                format!("mergelint-submit sha={sha} evidence=\"\""),
                "\"evidence=\"\"\" is not key=value",
            ),
            (
                format!("mergelint-submit sha={sha} evidence=\"notes.md"),
                "the value of evidence opens a quote and does not close it",
            ),
            (
                format!("mergelint-submit sha={sha} evidence=\"notes\".md"),
                "the value of evidence goes on after its closing quote",
            ),
            (
                format!("mergelint-submit sha={sha} evidence=\"C:\\notes\""),
                "the value of evidence has a backslash before neither a quote nor a backslash",
            ),
        ];
        for (line, problem) in cases {
            let invalid = parsed(&line).unwrap().unwrap_err();
            assert!(invalid.0.starts_with(problem), "{invalid}");
            assert!(
                invalid.0.ends_with(&format!("in the record \"{line}\"")),
                "{invalid}"
            );
        }
    }

    #[test]
    fn a_value_in_double_quotes_may_hold_spaces_quotes_and_backslashes() {
        let sha = "b".repeat(40);
        let record = parsed(&format!(
            r#"mergelint-verdict sha={sha} verdict="PASS" evidence="the \"notes\" for C:\\head.md" by=verifier"#
        ))
        .unwrap()
        .unwrap();
        assert_eq!(record.kind, RecordKind::Verdict(Verdict::Pass));
        assert_eq!(
            record.fields.get("evidence").map(String::as_str),
            Some(r#"the "notes" for C:\head.md"#)
        );
        assert_eq!(record.by, Actor::Agent("verifier".to_owned()));
        let plain = parsed(&format!(r#"mergelint-submit sha={sha} note=a"b"#))
            .unwrap()
            .unwrap();
        assert_eq!(plain.fields.get("note").map(String::as_str), Some(r#"a"b"#));
    }

    fn assembled(comments: &[(&str, String)]) -> Change {
        let comments: Vec<Comment> = comments
            .iter()
            .enumerate()
            .map(|(index, (writer, text))| Comment {
                writer: person(writer),
                may_record: *writer != "passerby",
                text: text.clone(),
                id: Some(format!("c{index}")),
                on: None,
                written: i64::try_from(index).ok().map(Moment),
            })
            .collect();
        let pull = Pull {
            head: Sha::parse(&"b".repeat(40)).unwrap(),
            opened_by: person("octo"),
            title: "title".to_owned(),
            body: "body".to_owned(),
            paths: vec!["src/list.rs".to_owned()],
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            comments,
        };
        Change::assemble(pull, "mergelint")
    }

    #[test]
    fn the_records_a_judgment_reads_are_the_newest_at_the_head_and_carried_ones_only_where_verdicts_carry()
     {
        let head = "b".repeat(40);
        let earlier = "a".repeat(40);
        let comments = |evidence: &Evidence| -> (Vec<Option<String>>, Option<Option<String>>) {
            (
                evidence
                    .checks
                    .iter()
                    .map(|record| record.comment.clone())
                    .collect(),
                evidence
                    .verdict
                    .as_ref()
                    .map(|record| record.comment.clone()),
            )
        };
        let c = |index: usize| Some(format!("c{index}"));
        let carried = assembled(&[
            (
                "octo",
                format!("mergelint-verdict sha={earlier} verdict=PASS by=v1"),
            ),
            ("octo", format!("mergelint-checks sha={head} result=fail")),
            (
                "octo",
                format!("mergelint-checks sha={head} result=pass check=rust"),
            ),
            (
                "octo",
                format!("mergelint-checks sha={head} result=pass replaces={earlier}"),
            ),
        ]);
        let evidence = carried.evidence(true);
        assert_eq!(comments(&evidence), (vec![c(2), c(3)], Some(c(0))));
        assert_eq!(evidence.replaces, [Sha::parse(&earlier).unwrap()]);
        assert_eq!(comments(&carried.evidence(false)), (vec![c(2), c(3)], None));
        let failing = assembled(&[
            (
                "octo",
                format!("mergelint-verdict sha={earlier} verdict=PASS by=v1"),
            ),
            (
                "octo",
                format!("mergelint-checks sha={head} result=pass replaces={earlier}"),
            ),
            ("octo", format!("mergelint-checks sha={head} result=fail")),
        ]);
        assert_eq!(comments(&failing.evidence(true)), (vec![c(2)], None));
        let twice = assembled(&[
            (
                "octo",
                format!("mergelint-verdict sha={head} verdict=FAIL by=v1"),
            ),
            (
                "octo",
                format!("mergelint-verdict sha={head} verdict=PASS by=v2"),
            ),
        ]);
        assert_eq!(comments(&twice.evidence(false)), (Vec::new(), Some(c(1))));
    }

    #[test]
    fn a_title_and_description_with_windows_line_endings_are_read_with_plain_newlines() {
        let pull = Pull {
            head: Sha::parse(&"b".repeat(40)).unwrap(),
            opened_by: person("octo"),
            title: "fix: one\r\n".to_owned(),
            body: "## Why\r\nIt flickered.\r\n".to_owned(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            comments: Vec::new(),
        };
        let change = Change::assemble(pull, "mergelint");
        assert_eq!(
            (change.title.as_str(), change.body.as_str()),
            ("fix: one\n", "## Why\nIt flickered.\n")
        );
    }

    #[test]
    fn a_failing_run_of_every_check_stops_a_verdict_carrying_whatever_order_its_lines_came_in() {
        let head = "b".repeat(40);
        let earlier = "a".repeat(40);
        let verdict = (
            "octo",
            format!("mergelint-verdict sha={earlier} verdict=PASS by=v1"),
        );
        let every = |result: &str| {
            (
                "octo",
                format!("mergelint-checks sha={head} result={result} replaces={earlier}"),
            )
        };
        let one = |name: &str, result: &str| {
            (
                "octo",
                format!("mergelint-checks sha={head} result={result} check={name}"),
            )
        };
        for comments in [
            vec![
                verdict.clone(),
                one("build", "fail"),
                one("test", "pass"),
                every("fail"),
            ],
            vec![
                verdict.clone(),
                every("fail"),
                one("build", "fail"),
                one("test", "pass"),
            ],
        ] {
            let change = assembled(&comments);
            assert_eq!(change.evidence(true).verdict, None, "{comments:?}");
            assert!(change.clone().carrying().verdict_at(&change.head).is_none());
        }
        let passed = assembled(&[verdict.clone(), one("test", "pass"), every("pass")]);
        assert!(passed.evidence(true).verdict.is_some());
        let failed_since = assembled(&[verdict.clone(), every("pass"), one("ui", "fail")]);
        assert_eq!(failed_since.evidence(true).verdict, None);
        let failed_before = assembled(&[verdict, one("ui", "fail"), every("pass")]);
        assert!(failed_before.evidence(true).verdict.is_some());
    }

    #[test]
    fn a_checks_record_may_name_the_one_check_it_is_about_and_no_other_record_may() {
        let sha = Sha::parse(&"b".repeat(40)).unwrap();
        let about = Scope {
            check: Some("mac-ui".to_owned()),
            ..Scope::default()
        };
        let line = Record::compose(
            "acme",
            &RecordKind::Checks { passed: true },
            &sha,
            None,
            &about,
        );
        assert_eq!(
            line,
            format!(
                "acme-checks sha={} result=pass check=mac-ui",
                "b".repeat(40)
            )
        );
        let read = Record::parse(&line, "acme", &person("octo"))
            .unwrap()
            .unwrap();
        assert_eq!(read.scope.check.as_deref(), Some("mac-ui"));
        let refused = |line: String| {
            let said = Record::parse(&line, "acme", &person("octo"))
                .unwrap()
                .unwrap_err()
                .0;
            said.split(" in the record")
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        assert_eq!(
            refused(format!(
                "acme-checks sha={} result=pass check=Mac_UI",
                "b".repeat(40)
            )),
            "check=Mac_UI is not lowercase words joined by hyphens"
        );
        assert_eq!(
            refused(format!(
                "acme-verdict sha={} verdict=PASS check=mac-ui",
                "b".repeat(40)
            )),
            "check= belongs on a checks record"
        );
    }

    #[test]
    fn a_time_is_read_as_seconds_since_1970_in_utc() {
        let read = |text: &str| Moment::parse(text).map(|moment| moment.0);
        assert_eq!(read("1970-01-01T00:00:00Z"), Ok(0));
        assert_eq!(read("2026-11-27T04:15:25Z"), Ok(1_795_752_925));
        assert_eq!(read("2026-11-27T13:15:25+09:00"), Ok(1_795_752_925));
        assert_eq!(read("2026-11-26T23:15:25-05:00"), Ok(1_795_752_925));
        assert_eq!(read("2026-11-27T04:15:25.123Z"), Ok(1_795_752_925));
        assert_eq!(read("2024-02-29T00:00:00Z"), Ok(1_709_164_800));
        assert_eq!(read("2000-03-01T00:00:00Z"), Ok(951_868_800));
        assert_eq!(read("1969-12-31T23:59:59Z"), Ok(-1));
        for wrong in [
            "",
            "2026-11-27",
            "2026-11-27 04:15:25Z",
            "2026-11-27T04:15:25",
            "2026-13-01T00:00:00Z",
            "2026-02-29T00:00:00Z",
            "1900-02-29T00:00:00Z",
            "2026-11-31T00:00:00Z",
            "2026-11-27T24:00:00Z",
            "2026-11-27T04:60:00Z",
            "2026-11-27T04:15:25.Z",
            "2026-11-27T04:15:25+0900",
            "2026-11-27T04:15:25+24:00",
            "2026-11-27T04:15:25Zjunk",
            "２026-11-27T04:15:25Z",
            "+026-11-27T04:15:25Z",
        ] {
            assert_eq!(read(wrong), Err(InvalidMoment(wrong.to_owned())), "{wrong}");
        }
        assert_eq!(Moment(100).seconds_since(Moment(40)), 60);
    }

    #[test]
    fn a_record_keeps_the_time_its_comment_was_written() {
        let head = "b".repeat(40);
        let change = assembled(&[
            ("octo", format!("mergelint-checks sha={head} result=pass")),
            (
                "hubot",
                format!("mergelint-verdict sha={head} verdict=PASS"),
            ),
        ]);
        let written: Vec<Option<Moment>> =
            change.records.iter().map(|record| record.written).collect();
        assert_eq!(written, [Some(Moment(0)), Some(Moment(1))]);
    }

    #[test]
    fn a_record_in_a_comment_written_on_a_commit_counts_only_when_it_is_about_that_commit() {
        let (head, earlier) = ("b".repeat(40), "a".repeat(40));
        let on_earlier = |text: String| Comment {
            writer: person("hubot"),
            may_record: true,
            text,
            id: None,
            on: Sha::parse(&earlier).ok(),
            written: None,
        };
        let pull = Pull {
            head: Sha::parse(&head).unwrap(),
            opened_by: person("octo"),
            title: "title".to_owned(),
            body: "body".to_owned(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            comments: vec![
                on_earlier(format!("mergelint-verdict sha={earlier} verdict=FAIL")),
                on_earlier(format!(
                    "mergelint-verdict sha={head} verdict=PASS\n\nAs said at sha={earlier}."
                )),
                on_earlier("mergelint-verdict sha=short verdict=PASS".to_owned()),
            ],
        };
        let change = Change::assemble(pull, "mergelint");
        let kept: Vec<(&RecordKind, &str)> = change
            .records
            .iter()
            .map(|record| (&record.kind, record.sha.as_str()))
            .collect();
        assert_eq!(
            kept,
            [(&RecordKind::Verdict(Verdict::Fail), earlier.as_str())]
        );
        assert_eq!(change.rejected.len(), 1, "{:?}", change.rejected);
    }

    #[test]
    fn a_change_takes_its_records_from_the_first_line_of_each_comment() {
        let sha = "b".repeat(40);
        let change = assembled(&[
            ("octo", "Thanks!".to_owned()),
            (
                "octo",
                format!("mergelint-checks sha={sha} result=pass\r\n\r\nAll green."),
            ),
            (
                "octo",
                format!("See below.\nmergelint-verdict sha={sha} verdict=PASS"),
            ),
            ("hubot", format!("mergelint-verdict sha={sha} verdict=FAIL")),
            (
                "hubot",
                "mergelint-verdict sha=short verdict=PASS".to_owned(),
            ),
        ]);
        let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
        assert_eq!(
            kinds,
            [
                &RecordKind::Checks { passed: true },
                &RecordKind::Verdict(Verdict::Fail)
            ]
        );
        assert_eq!(change.records[1].by, person("hubot"));
        let sources: Vec<Option<&str>> = change
            .records
            .iter()
            .map(|record| record.comment.as_deref())
            .collect();
        assert_eq!(sources, [Some("c1"), Some("c3")]);
        assert_eq!(change.rejected.len(), 1);
        assert_eq!(change.author, person("octo"));
    }

    #[test]
    fn records_may_sit_in_a_leading_html_comment_where_people_do_not_see_them() {
        let sha = "b".repeat(40);
        let change = assembled(&[
            (
                "octo",
                format!(
                    "<!--\nmergelint-submit sha={sha} by=worker\nmergelint-checks sha={sha} result=pass\n-->\n### Checks passed\n\nmergelint-verdict sha={sha} verdict=PASS"
                ),
            ),
            (
                "hubot",
                format!("<!-- mergelint-verdict sha={sha} verdict=FAIL -->\n### Verdict"),
            ),
            ("hubot", "<!-- just a note -->\nHello.".to_owned()),
            (
                "hubot",
                "<!--\nmergelint-verdict sha=short verdict=PASS\n-->".to_owned(),
            ),
            (
                "hubot",
                format!("<!-- mergelint-verdict sha={sha} verdict=PASS"),
            ),
        ]);
        let kinds: Vec<&RecordKind> = change.records.iter().map(|record| &record.kind).collect();
        assert_eq!(
            kinds,
            [
                &RecordKind::Submitted,
                &RecordKind::Checks { passed: true },
                &RecordKind::Verdict(Verdict::Fail)
            ]
        );
        assert_eq!(change.author, Actor::Agent("worker".to_owned()));
        assert_eq!(change.rejected.len(), 1);
    }

    #[test]
    fn a_record_from_someone_who_may_not_write_records_does_not_count() {
        let sha = "b".repeat(40);
        let pass = format!("mergelint-verdict sha={sha} verdict=PASS by=verifier");
        let change = assembled(&[
            ("passerby", pass.clone()),
            ("passerby", format!("mergelint-submit sha={sha} by=someone")),
            ("passerby", "Nice work!".to_owned()),
        ]);
        assert!(change.records.is_empty());
        assert_eq!(change.author, person("octo"));
        assert_eq!(change.rejected.len(), 2);
        assert_eq!(
            change.rejected[0],
            format!("passerby may not write records here, so this one does not count: \"{pass}\"")
        );
    }

    #[test]
    fn the_newest_submit_record_names_the_author_instead_of_the_account() {
        let sha = "b".repeat(40);
        let change = assembled(&[
            ("octo", format!("mergelint-submit sha={sha} by=first")),
            ("octo", format!("mergelint-submit sha={sha} by=worker")),
        ]);
        assert_eq!(change.author, Actor::Agent("worker".to_owned()));
    }

    #[test]
    fn only_pass_and_pass_with_notes_pass() {
        let passing = [Verdict::Pass, Verdict::PassWithNotes];
        let failing = [Verdict::Fail, Verdict::CannotRun, Verdict::NotRun];
        assert!(passing.into_iter().all(Verdict::passes));
        assert!(!failing.into_iter().any(Verdict::passes));
    }
    #[test]
    fn whoever_started_first_is_verifying_until_a_verdict_or_a_take_over_from_them() {
        let head = Sha::parse(&"b".repeat(40)).unwrap();
        let elsewhere = Sha::parse(&"a".repeat(40)).unwrap();
        let record = |kind: RecordKind, by: &str, sha: &Sha| Record {
            kind,
            sha: sha.clone(),
            by: Actor::Agent(by.to_owned()),
            account: person("octo"),
            comment: None,
            written: None,
            scope: Scope::default(),
            fields: Default::default(),
        };
        let start = |by: &str, from: Option<&str>| {
            record(
                RecordKind::VerifyStarted {
                    from: from.map(str::to_owned),
                },
                by,
                &head,
            )
        };
        let verdict = || record(RecordKind::Verdict(Verdict::Fail), "a", &head);
        let cases: Vec<(Vec<Record>, Option<&str>)> = vec![
            (vec![], None),
            (vec![start("a", None)], Some("a")),
            (vec![start("a", None), start("b", None)], Some("a")),
            (vec![start("a", None), start("b", Some("a"))], Some("b")),
            (vec![start("a", None), start("b", Some("c"))], Some("a")),
            (
                vec![
                    start("a", None),
                    start("b", Some("a")),
                    start("c", Some("a")),
                ],
                Some("b"),
            ),
            (vec![start("b", Some("a"))], Some("b")),
            (vec![start("a", None), verdict()], None),
            (
                vec![start("a", None), verdict(), start("b", None)],
                Some("b"),
            ),
            (
                vec![record(
                    RecordKind::VerifyStarted { from: None },
                    "a",
                    &elsewhere,
                )],
                None,
            ),
            (
                vec![
                    start("a", None),
                    record(RecordKind::Verdict(Verdict::Pass), "a", &elsewhere),
                    record(RecordKind::Checks { passed: true }, "w", &head),
                    record(RecordKind::Submitted, "w", &head),
                ],
                Some("a"),
            ),
        ];
        for (records, holder) in cases {
            let change = Change {
                head: head.clone(),
                author: person("octo"),
                title: String::new(),
                body: String::new(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                loosens: Vec::new(),
                records: records.clone(),
                rejected: Vec::new(),
                lines: None,
            };
            assert_eq!(
                change.verifying().map(Actor::to_string).as_deref(),
                holder,
                "{records:?}"
            );
        }
    }
    #[test]
    fn a_verdict_is_carried_onto_a_head_that_passed_its_checks_and_replaces_its_commit() {
        let sha = |letter: &str| Sha::parse(&letter.repeat(40)).unwrap();
        let (head, second, first) = (sha("b"), sha("c"), sha("d"));
        let record = |kind: RecordKind, at: &Sha, replaces: Option<&Sha>| Record {
            kind,
            sha: at.clone(),
            by: Actor::Agent("someone".to_owned()),
            account: person("octo"),
            comment: None,
            written: None,
            scope: Scope {
                replaces: replaces.cloned(),
                ..Scope::default()
            },
            fields: Default::default(),
        };
        let verdict = |at: &Sha| record(RecordKind::Verdict(Verdict::Pass), at, None);
        let checks = |passed: bool, at: &Sha, replaces: Option<&Sha>| {
            record(RecordKind::Checks { passed }, at, replaces)
        };
        let cases: Vec<(Vec<Record>, bool)> = vec![
            (
                vec![verdict(&first), checks(true, &head, Some(&first))],
                true,
            ),
            (vec![verdict(&first), checks(true, &head, None)], false),
            (
                vec![verdict(&first), checks(true, &head, Some(&second))],
                false,
            ),
            (
                vec![verdict(&first), checks(false, &head, Some(&first))],
                false,
            ),
            (vec![verdict(&first)], false),
            (
                vec![
                    verdict(&first),
                    checks(true, &head, Some(&first)),
                    checks(true, &head, None),
                ],
                true,
            ),
            (
                vec![
                    verdict(&first),
                    checks(true, &head, Some(&first)),
                    checks(false, &head, None),
                ],
                false,
            ),
            (
                vec![
                    verdict(&first),
                    checks(false, &second, Some(&first)),
                    checks(true, &head, Some(&second)),
                ],
                true,
            ),
            (
                vec![
                    verdict(&first),
                    checks(true, &second, None),
                    checks(true, &head, Some(&second)),
                ],
                false,
            ),
            (
                vec![
                    verdict(&first),
                    checks(true, &first, Some(&head)),
                    checks(true, &head, Some(&first)),
                ],
                true,
            ),
        ];
        for (records, carried) in cases {
            let change = Change {
                head: head.clone(),
                author: person("octo"),
                title: String::new(),
                body: String::new(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                loosens: Vec::new(),
                records: records.clone(),
                rejected: Vec::new(),
                lines: None,
            }
            .carrying();
            assert_eq!(change.records[0].sha == head, carried, "{records:?}");
            assert_eq!(change.records[1..], records[1..]);
        }
        let mut long: Vec<Record> = vec![verdict(&sha("0"))];
        let chain: Vec<Sha> = "0123456789a".chars().map(|c| sha(&c.to_string())).collect();
        for pair in chain.windows(2) {
            long.push(checks(true, &pair[1], Some(&pair[0])));
        }
        long.push(checks(true, &head, Some(&chain[10])));
        let too_far = Change {
            head: head.clone(),
            author: person("octo"),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            ci: Vec::new(),
            span: None,
            proposed: Default::default(),
            loosens: Vec::new(),
            records: long,
            rejected: Vec::new(),
            lines: None,
        }
        .carrying();
        assert_ne!(too_far.records[0].sha, head);
    }

    #[test]
    fn the_last_verified_commit_is_the_newest_other_commit_whose_verdict_can_be_built_on() {
        let sha = |letter: &str| Sha::parse(&letter.repeat(40)).unwrap();
        let record = |verdict: Verdict, at: &str| Record {
            kind: RecordKind::Verdict(verdict),
            sha: sha(at),
            by: Actor::Agent("verifier".to_owned()),
            account: person("octo"),
            comment: None,
            written: None,
            scope: Scope::default(),
            fields: Default::default(),
        };
        let after = |mut verdict: Record, earlier: &str| {
            verdict.scope.after = Some(sha(earlier));
            verdict
        };
        let cases: Vec<(Vec<Record>, Option<&str>)> = vec![
            (vec![], None),
            (vec![record(Verdict::Pass, "b")], None),
            (vec![record(Verdict::Fail, "a")], Some("a")),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    record(Verdict::PassWithNotes, "a"),
                ],
                Some("a"),
            ),
            (
                vec![record(Verdict::Pass, "c"), record(Verdict::NotRun, "a")],
                Some("c"),
            ),
            (vec![record(Verdict::CannotRun, "a")], None),
            (
                vec![record(Verdict::Fail, "a"), record(Verdict::Pass, "b")],
                Some("a"),
            ),
            (
                vec![record(Verdict::Pass, "a"), record(Verdict::NotRun, "a")],
                None,
            ),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    record(Verdict::Pass, "a"),
                    record(Verdict::CannotRun, "a"),
                ],
                Some("c"),
            ),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    after(record(Verdict::Pass, "a"), "d"),
                ],
                Some("c"),
            ),
            (
                vec![
                    record(Verdict::Pass, "c"),
                    after(record(Verdict::Pass, "a"), "c"),
                ],
                Some("a"),
            ),
        ];
        for (records, expected) in cases {
            let change = Change {
                head: sha("b"),
                author: person("octo"),
                title: String::new(),
                body: String::new(),
                paths: Vec::new(),
                ci: Vec::new(),
                span: None,
                proposed: Default::default(),
                loosens: Vec::new(),
                records: records.clone(),
                rejected: Vec::new(),
                lines: None,
            };
            assert_eq!(
                change.last_verified().map(Sha::as_str),
                expected.map(|letter| letter.repeat(40)).as_deref(),
                "{records:?}"
            );
        }
    }
}
