use mergelint_config::parse;
use mergelint_engine::{Judgment, Plugin, Registry, Report, RuleDefinition, Ruleset};
use mergelint_model::{
    Actor, Change, Delta, Found, Level, Options, Record, RecordKind, RuleId, Scope, Severity, Sha,
    Span, Verdict, Wanted,
};
use mergelint_ports::{
    ChangeSource, Checkout, Lander, LocalError, PassCache, Ran, RecordWriter, Runner, SourceError,
    Turn, Unreplayed,
};
use mergelint_runtime::{
    Askers, Bench, CheckError, Checked, Checking, Dock, Hold, How, Landing, Machine, Order,
    Recorded, Started, Told, Wording, rehearse, submit, verify_start,
};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::sync::LazyLock;

fn verdict(
    bench: Bench<'_>,
    reference: &str,
    verdict: Verdict,
    by: Option<&str>,
    notes: Option<&str>,
    config: &mergelint_config::Config,
) -> Result<Recorded, CheckError> {
    mergelint_runtime::verdict(
        bench,
        reference,
        verdict,
        by,
        How {
            notes,
            whole: false,
            head: None,
        },
        config,
    )
}

fn land(
    dock: Dock<'_>,
    reference: &str,
    by: Option<&str>,
    config: &mergelint_config::Config,
    message: Option<&mergelint_model::Message>,
) -> Result<Landing, CheckError> {
    mergelint_runtime::land(
        dock,
        reference,
        config,
        Order {
            by,
            message: message.map(Wording::Given),
            ..Order::default()
        },
    )
}

fn sha(letter: &str) -> Sha {
    Sha::parse(&letter.repeat(40)).unwrap()
}

fn verified(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    let passed = change.records.iter().any(|record| {
        record.kind == RecordKind::Verdict(Verdict::Pass) && record.sha == change.head
    });
    if passed {
        Vec::new()
    } else {
        vec![
            Found::verifier(
                "nobody verified the head".to_owned(),
                "record a verdict with `mergelint verdict <change> PASS`",
            )
            .held_by(change.verifying()),
        ]
    }
}

static RULES: LazyLock<Ruleset> = LazyLock::new(|| {
    let registry = Registry::with([Plugin {
        name: "sample",
        rules: vec![RuleDefinition {
            name: "verified",
            summary: "Someone verified the head.",
            options: &[],
            reads: &[],
            judgment: Judgment::Facts(verified),
        }],
        presets: Vec::new(),
    }])
    .unwrap();
    let on = Level {
        rule: RuleId::parse("sample/verified").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    registry.ruleset(&[], &[on]).unwrap()
});

fn recorded(kind: RecordKind, at: &str, comment: &str) -> Record {
    Record {
        kind,
        sha: sha(at),
        by: Actor::Agent("someone".to_owned()),
        account: Actor::Person("octo".to_owned()),
        comment: Some(comment.to_owned()),
        written: None,
        scope: Scope::default(),
        fields: Default::default(),
    }
}

#[derive(Debug)]
struct Forge {
    head: Sha,
    recorded: Vec<Record>,
    readable: Cell<usize>,
    stale: bool,
    moves_to: Option<Sha>,
    rejects_what_is_written: bool,
    span: Option<Span>,
    paths: Vec<String>,
    shows_what_was_written: bool,
    shown_first: Vec<Record>,
    shown_last: Vec<Record>,
    changed_since: Option<Delta>,
    cannot_say_what_changed: bool,
    asked_since: RefCell<Vec<String>>,
    lands: bool,
    admits: bool,
    takes_records: bool,
    landed: RefCell<Vec<String>>,
    messages: RefCell<Vec<Option<String>>>,
    body: RefCell<String>,
    onto: (Option<Sha>, Option<Sha>),
    draft: bool,
    state: mergelint_model::State,
    readied: RefCell<Vec<String>>,
    written: RefCell<Vec<String>>,
    amended: RefCell<Vec<String>>,
    retired: RefCell<Vec<String>>,
}

impl ChangeSource for Forge {
    fn change(&self, _: &str) -> Result<Change, SourceError> {
        if self.readable.get() == 0 {
            return Err(SourceError("the forge stopped answering".to_owned()));
        }
        self.readable.set(self.readable.get() - 1);
        let mut records = self.recorded.clone();
        if !self.stale && !self.written.borrow().is_empty() {
            records.extend(self.shown_first.iter().cloned());
        }
        if !self.stale {
            for comment in self.written.borrow().iter() {
                if self.shows_what_was_written {
                    records.extend(
                        comment
                            .lines()
                            .filter_map(|line| {
                                Record::parse(line, "mergelint", &Actor::Person("octo".to_owned()))
                            })
                            .flatten(),
                    );
                } else {
                    records.push(recorded(
                        RecordKind::Checks { passed: true },
                        "b",
                        "just-written",
                    ));
                }
            }
        }
        let written = !self.written.borrow().is_empty();
        if written && !self.stale {
            records.extend(self.shown_last.iter().cloned());
        }
        let rejected = if written && self.rejects_what_is_written {
            records.retain(|record| !matches!(record.kind, RecordKind::VerifyStarted { .. }));
            vec!["passerby may not write records here".to_owned()]
        } else {
            Vec::new()
        };
        Ok(Change {
            head: match (&self.moves_to, written) {
                (Some(moved), true) => moved.clone(),
                _ => self.head.clone(),
            },
            author: Actor::Agent("worker".to_owned()),
            title: String::new(),
            body: self.body.borrow().clone(),
            paths: self.paths.clone(),
            ci: Vec::new(),
            span: self.span.clone(),
            proposed: mergelint_model::Proposed {
                draft: self.draft,
                state: self.state,
                onto: if written {
                    self.onto.1.clone()
                } else {
                    self.onto.0.clone()
                },
                ..mergelint_model::Proposed::default()
            },
            loosens: Vec::new(),
            records,
            rejected,
            lines: None,
        })
    }

    fn since(&self, _: &str, _: &Change, earlier: &Sha) -> Result<Option<Delta>, SourceError> {
        if self.cannot_say_what_changed {
            return Err(SourceError("the forge did not answer".to_owned()));
        }
        Ok(self.changed(earlier))
    }
}

impl Forge {
    fn changed(&self, earlier: &Sha) -> Option<Delta> {
        self.asked_since.borrow_mut().push(earlier.to_string());
        self.changed_since
            .clone()
            .filter(|delta| delta.after == *earlier)
    }
}

impl Lander for Forge {
    fn admits(&self, reference: &str) -> Result<(), SourceError> {
        if self.admits {
            Ok(())
        } else {
            Err(SourceError(format!("{reference} is somewhere else")))
        }
    }

    fn land(
        &self,
        reference: &str,
        head: &Sha,
        merging: &mergelint_ports::Merging<'_>,
    ) -> Result<Sha, SourceError> {
        let method = merging.method;
        self.landed
            .borrow_mut()
            .push(format!("{reference} at {head} by {method:?}"));
        self.messages
            .borrow_mut()
            .push(merging.message.map(str::to_owned));
        if self.lands {
            Ok(sha("e"))
        } else {
            Err(SourceError("the head moved".to_owned()))
        }
    }

    fn ready(&self, reference: &str, head: &Sha) -> Result<(), SourceError> {
        self.readied
            .borrow_mut()
            .push(format!("{reference} at {head}"));
        Ok(())
    }
}

impl RecordWriter for Forge {
    fn write(&self, reference: &str, comment: &str) -> Result<Option<String>, SourceError> {
        if !self.takes_records {
            return Err(SourceError("comments are locked".to_owned()));
        }
        self.written
            .borrow_mut()
            .push(format!("{reference}: {comment}"));
        Ok(Some("41".to_owned()))
    }

    fn amend(&self, reference: &str, written: &str, comment: &str) -> Result<(), SourceError> {
        self.amended
            .borrow_mut()
            .push(format!("{reference}#{written}: {comment}"));
        Ok(())
    }

    fn retire(&self, comments: &[String]) -> Result<(), SourceError> {
        self.retired.borrow_mut().extend(comments.iter().cloned());
        Ok(())
    }
}

#[derive(Debug)]
struct Desk {
    head: Sha,
    clean: bool,
    tree: RefCell<Option<String>>,
    under_its_paths: RefCell<Option<String>>,
    ran: RefCell<Vec<String>>,
    remembered: RefCell<BTreeSet<(String, String, String)>>,
    waited: RefCell<Vec<String>>,
    passes_elsewhere_meanwhile: RefCell<Vec<(String, String, String)>>,
    committed: String,
    replayed: Result<String, Unreplayed>,
    replays_asked: RefCell<Vec<String>>,
    touched: Option<Vec<String>>,
}

#[derive(Debug)]
struct Waited;

impl Turn for Waited {}

impl Checkout for Desk {
    fn touched(&self) -> Result<Option<Vec<String>>, LocalError> {
        Ok(self.touched.clone())
    }

    fn head(&self) -> Result<Sha, LocalError> {
        Ok(self.head.clone())
    }

    fn clean(&self) -> Result<bool, LocalError> {
        Ok(self.clean)
    }

    fn tree(&self) -> Result<String, LocalError> {
        self.tree
            .borrow()
            .clone()
            .ok_or_else(|| LocalError("not a checkout".to_owned()))
    }

    fn tree_under(&self, _: &str, _: &dyn Fn(&str) -> bool) -> Result<String, LocalError> {
        self.under_its_paths
            .borrow()
            .clone()
            .ok_or_else(|| LocalError("git could not list the files".to_owned()))
    }

    fn tree_at(&self, commit: &Sha) -> Result<String, LocalError> {
        if *commit == self.head {
            Ok(self.committed.clone())
        } else {
            Err(LocalError(format!("{commit} is not checked out here")))
        }
    }

    fn replayed(&self, base_then: &Sha, head_then: &Sha, onto: &Sha) -> Result<String, Unreplayed> {
        self.replays_asked
            .borrow_mut()
            .push(format!("{head_then} since {base_then} onto {onto}"));
        self.replayed.clone()
    }
}

impl Runner for Desk {
    fn run(&self, command: &str) -> Result<Ran, LocalError> {
        self.ran.borrow_mut().push(command.to_owned());
        Ok(Ran {
            passed: !command.contains("broken"),
            output: format!("output of {command}\n"),
            took: 7,
        })
    }
}

impl PassCache for Desk {
    fn passed(&self, tree: &str, name: &str, command: &str) -> bool {
        let key = (tree.to_owned(), name.to_owned(), command.to_owned());
        self.remembered.borrow().contains(&key)
    }

    fn remember(&self, tree: &str, name: &str, command: &str) {
        let key = (tree.to_owned(), name.to_owned(), command.to_owned());
        self.remembered.borrow_mut().insert(key);
    }

    fn turn(&self, tree: &str, name: &str) -> Box<dyn Turn> {
        self.waited.borrow_mut().push(format!("{tree}/{name}"));
        self.remembered
            .borrow_mut()
            .extend(self.passes_elsewhere_meanwhile.borrow_mut().drain(..));
        Box::new(Waited)
    }
}

fn forge(head: &str) -> Forge {
    Forge {
        head: sha(head),
        recorded: Vec::new(),
        readable: Cell::new(usize::MAX),
        stale: false,
        moves_to: None,
        rejects_what_is_written: false,
        span: None,
        paths: Vec::new(),
        shows_what_was_written: false,
        shown_first: Vec::new(),
        shown_last: Vec::new(),
        changed_since: None,
        cannot_say_what_changed: false,
        asked_since: RefCell::new(Vec::new()),
        lands: true,
        admits: true,
        takes_records: true,
        landed: RefCell::new(Vec::new()),
        messages: RefCell::new(Vec::new()),
        body: RefCell::new(String::new()),
        onto: (Some(sha("f")), Some(sha("f"))),
        draft: false,
        state: mergelint_model::State::Open,
        readied: RefCell::new(Vec::new()),
        written: RefCell::new(Vec::new()),
        amended: RefCell::new(Vec::new()),
        retired: RefCell::new(Vec::new()),
    }
}

fn desk(head: &str, clean: bool) -> Desk {
    Desk {
        head: sha(head),
        clean,
        tree: RefCell::new(Some("tree-one".to_owned())),
        under_its_paths: RefCell::new(Some("ui-one".to_owned())),
        ran: RefCell::new(Vec::new()),
        remembered: RefCell::new(BTreeSet::new()),
        waited: RefCell::new(Vec::new()),
        passes_elsewhere_meanwhile: RefCell::new(Vec::new()),
        committed: "tree-one".to_owned(),
        replayed: Err(Unreplayed::Conflicts),
        replays_asked: RefCell::new(Vec::new()),
        touched: None,
    }
}

fn machine(desk: &Desk) -> Machine<'_> {
    Machine {
        checkout: desk,
        runner: desk,
        cache: desk,
    }
}

fn bench<'a>(forge: &'a Forge, desk: &'a Desk) -> Bench<'a> {
    Bench {
        changes: forge,
        records: forge,
        machine: machine(desk),
        rules: Some(&RULES),
        askers: Askers {
            oracle: None,
            commands: None,
            process: None,
        },
    }
}

const PASSING: &str = "[checks.lint]\nrun = \"lint .\"\n\n[checks.test]\nrun = \"test all\"\n";
const FAILING: &str = "[checks.lint]\nrun = \"broken lint\"\n\n[checks.test]\nrun = \"test all\"\n\n[checks.types]\nrun = \"broken types\"\n";

#[test]
fn a_merged_pull_request_is_not_checked_and_nothing_is_run_or_written() {
    let mut forge = forge("b");
    forge.state = mergelint_model::State::Merged;
    let desk = desk("b", true);
    let refused = check(
        bench(&forge, &desk),
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the change 7 is merged already: nothing is left to judge, record or land"
    );
    assert!(desk.ran.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn every_declared_check_runs_and_a_pass_is_recorded_at_the_head() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let checked = check(
        bench(&forge, &desk),
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    assert!(checked.tried.failed.is_empty());
    assert_eq!(checked.head, sha("b"));
    assert_eq!(*desk.ran.borrow(), ["lint .", "test all"]);
    let written = forge.written.borrow();
    let head = "b".repeat(40);
    assert_eq!(written.len(), 1);
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-checks sha={head} result=pass check=lint ms=7\nmergelint-checks sha={head} result=pass check=test ms=7\nmergelint-checks sha={head} result=pass ms=14\n-->\n### ✅ Checks passed\n\nThe checks this repository declares in `mergelint.toml` were run on commit `bbbbbbbbbbbb`, and all of them passed.\n\n| Check | Command | Result |\n| --- | --- | --- |\n| `lint` | `lint .` | ✅ passed in <1s |\n| `test` | `test all` | ✅ passed in <1s |\n"
        )),
        "{}",
        written[0]
    );
    assert!(written[0].contains(&format!("it counts for commit {head} only")));
}

#[test]
fn a_check_for_paths_the_change_does_not_touch_is_not_run_and_the_others_record_a_pass() {
    let untouched = Forge {
        paths: vec!["docs/guide.md".to_owned()],
        ..forge("b")
    };
    let first = desk("b", true);
    let config = parse(
        "[checks.lint]\nrun = \"lint .\"\n\n[checks.screens]\nrun = \"screens\"\nwhen = { paths = [\"ui/**\"] }\n",
    )
    .unwrap();
    let checked = check(
        bench(&untouched, &first),
        "7",
        &config,
        false,
        Told::default(),
    )
    .unwrap();
    assert_eq!(checked.tried.skipped, ["screens"]);
    assert_eq!(*first.ran.borrow(), ["lint ."]);
    let written = untouched.written.borrow();
    assert!(
        written[0].contains("result=pass ms=7\n")
            && written[0].contains("result=pass check=lint ms=7\n")
            && !written[0].contains("check=screens")
            && written[0].contains(
                "| `lint` | `lint .` | ✅ passed in <1s |\n| `screens` | `screens` | ➖ not run: not for the paths this change touches |\n"
            ),
        "{}",
        written[0]
    );
    let touched = Forge {
        paths: vec!["ui/home.tsx".to_owned()],
        ..forge("b")
    };
    let second = desk("b", true);
    let checked = check(
        bench(&touched, &second),
        "7",
        &config,
        true,
        Told::default(),
    )
    .unwrap();
    assert!(checked.tried.skipped.is_empty());
    assert_eq!(*second.ran.borrow(), ["lint .", "screens"]);
}

#[test]
fn a_change_no_check_is_for_records_a_pass_and_says_none_was_run() {
    let untouched = Forge {
        paths: vec!["docs/guide.md".to_owned()],
        ..forge("b")
    };
    let quiet = desk("b", true);
    let config =
        parse("[checks.screens]\nrun = \"screens\"\nwhen = { paths = [\"ui/**\"] }\n").unwrap();
    let checked = check(
        bench(&untouched, &quiet),
        "7",
        &config,
        false,
        Told::default(),
    )
    .unwrap();
    assert!(quiet.ran.borrow().is_empty() && checked.tried.failed.is_empty());
    let written = untouched.written.borrow();
    assert!(
        written[0].contains("result=pass\n")
            && written[0].contains("None of the checks this repository declares in `mergelint.toml` is for the paths this change touches, so none was run on commit `bbbbbbbbbbbb`."),
        "{}",
        written[0]
    );
}

#[test]
fn a_failure_is_counted_among_the_checks_that_ran_for_these_paths() {
    let untouched = Forge {
        paths: vec!["docs/guide.md".to_owned()],
        ..forge("b")
    };
    let first = desk("b", true);
    let config = parse(
        "[checks.lint]\nrun = \"broken lint\"\n\n[checks.screens]\nrun = \"screens\"\nwhen = { paths = [\"ui/**\"] }\n",
    )
    .unwrap();
    check(
        bench(&untouched, &first),
        "7",
        &config,
        false,
        Told::default(),
    )
    .unwrap();
    assert!(
        untouched.written.borrow()[0].contains("for the paths this change touches were run on commit `bbbbbbbbbbbb`, and 1 of 1 failed."),
        "{}",
        untouched.written.borrow()[0]
    );
}

#[test]
fn a_rehearsal_skips_a_check_for_paths_the_work_here_does_not_touch_when_git_says_which_it_touches()
{
    let config = parse(
        "[checks.lint]\nrun = \"lint .\"\n\n[checks.screens]\nrun = \"screens\"\nwhen = { paths = [\"ui/**\"] }\n",
    )
    .unwrap();
    let docs = Desk {
        touched: Some(vec!["docs/guide.md".to_owned()]),
        ..desk("b", true)
    };
    let tried = rehearse(machine(&docs), &config, false).unwrap();
    assert_eq!(
        (tried.skipped.as_slice(), tried.unscoped),
        (&["screens".to_owned()][..], false)
    );
    assert_eq!(*docs.ran.borrow(), ["lint ."]);
    let ui = Desk {
        touched: Some(vec!["ui/home.tsx".to_owned()]),
        ..desk("b", true)
    };
    rehearse(machine(&ui), &config, true).unwrap();
    assert_eq!(*ui.ran.borrow(), ["lint .", "screens"]);
    let unknown = desk("b", true);
    let tried = rehearse(machine(&unknown), &config, true).unwrap();
    assert!(tried.skipped.is_empty() && tried.unscoped);
    assert_eq!(*unknown.ran.borrow(), ["lint .", "screens"]);
    let plain = desk("b", true);
    let tried = rehearse(machine(&plain), &parse(PASSING).unwrap(), true).unwrap();
    assert!(!tried.unscoped);
}

#[test]
fn a_failing_check_does_not_stop_the_others_and_a_fail_is_recorded_with_their_names() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let checked = check(
        bench(&forge, &desk),
        "7",
        &parse(FAILING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    assert_eq!(desk.ran.borrow().len(), 3);
    let failed: Vec<(&str, &str)> = checked
        .tried
        .failed
        .iter()
        .map(|check| (check.name.as_str(), check.output.as_str()))
        .collect();
    assert_eq!(
        failed,
        [
            ("lint", "output of broken lint\n"),
            ("types", "output of broken types\n")
        ]
    );
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-checks sha={head} result=fail check=lint ms=7\nmergelint-checks sha={head} result=pass check=test ms=7\nmergelint-checks sha={head} result=fail check=types ms=7\nmergelint-checks sha={head} result=fail ms=21\n-->\n### ❌ Checks failed\n\nThe checks this repository declares in `mergelint.toml` were run on commit `bbbbbbbbbbbb`, and 2 of 3 failed.\n",
            head = "b".repeat(40)
        )),
        "{}",
        written[0]
    );
    assert!(written[0].contains(
        "| `lint` | `broken lint` | ❌ failed in <1s |\n| `test` | `test all` | ✅ passed in <1s |\n| `types` | `broken types` | ❌ failed in <1s |\n"
    ));
    assert!(written[0].contains("The output is not posted here"));
    assert!(!written[0].contains("output of broken lint"));
}

#[test]
fn the_configured_prefix_starts_the_record() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse(&format!("{PASSING}\n[records]\nprefix = \"acme\"\n")).unwrap();
    check(bench(&forge, &desk), "7", &config, false, Told::default()).unwrap();
    assert!(forge.written.borrow()[0].starts_with("7: <!--\nacme-checks sha="));
}

#[test]
fn nothing_runs_or_is_recorded_on_a_checkout_with_changes_outside_its_commit() {
    let (forge, desk) = (forge("b"), desk("b", false));
    assert_eq!(
        check(
            bench(&forge, &desk),
            "7",
            &parse(PASSING).unwrap(),
            false,
            Told::default()
        )
        .unwrap_err(),
        CheckError::Dirty(sha("b"))
    );
    assert!(desk.ran.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn nothing_runs_or_is_recorded_on_a_checkout_that_is_not_the_pull_requests_head() {
    let (forge, desk) = (forge("b"), desk("a", true));
    assert_eq!(
        check(
            bench(&forge, &desk),
            "7",
            &parse(PASSING).unwrap(),
            false,
            Told::default()
        )
        .unwrap_err(),
        CheckError::NotAtHead {
            head: sha("b"),
            checkout: sha("a")
        }
    );
    assert!(desk.ran.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_file_that_declares_no_checks_is_an_error_not_a_pass() {
    let (forge, desk) = (forge("b"), desk("b", true));
    assert_eq!(
        check(
            bench(&forge, &desk),
            "7",
            &parse("").unwrap(),
            false,
            Told::default()
        )
        .unwrap_err(),
        CheckError::NoChecks
    );
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_rehearsal_runs_the_checks_on_whatever_is_there_and_records_nothing() {
    let dirty = desk("a", false);
    let tried = rehearse(machine(&dirty), &parse(FAILING).unwrap(), false).unwrap();
    let names: Vec<&str> = tried
        .failed
        .iter()
        .map(|check| check.name.as_str())
        .collect();
    assert_eq!(names, ["lint", "types"]);
    assert_eq!(dirty.ran.borrow().len(), 3);
    assert_eq!(
        rehearse(machine(&dirty), &parse("").unwrap(), false).unwrap_err(),
        CheckError::NoChecks
    );
}

#[test]
fn a_check_that_passed_on_exactly_these_files_is_not_run_again() {
    let desk = desk("b", false);
    let config = parse(PASSING).unwrap();
    let first = rehearse(machine(&desk), &config, false).unwrap();
    assert!(first.reused.is_empty());
    let second = rehearse(machine(&desk), &config, false).unwrap();
    assert_eq!(second.reused, ["lint", "test"]);
    assert!(second.failed.is_empty());
    assert_eq!(desk.ran.borrow().len(), 2);
}

#[test]
fn a_pass_recorded_after_a_rehearsal_on_the_same_files_runs_nothing_and_still_records() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse(PASSING).unwrap();
    rehearse(machine(&desk), &config, false).unwrap();
    let checked = check(bench(&forge, &desk), "7", &config, false, Told::default()).unwrap();
    assert_eq!(checked.tried.reused, ["lint", "test"]);
    assert_eq!(desk.ran.borrow().len(), 2);
    assert_eq!(forge.written.borrow().len(), 1);
}

#[test]
fn changed_files_a_changed_command_a_failure_or_asking_for_fresh_runs_the_check_again() {
    let desk = desk("b", false);
    let config = parse(PASSING).unwrap();
    rehearse(machine(&desk), &config, false).unwrap();
    *desk.tree.borrow_mut() = Some("tree-two".to_owned());
    assert!(
        rehearse(machine(&desk), &config, false)
            .unwrap()
            .reused
            .is_empty()
    );
    let edited = parse(&PASSING.replace("lint .", "lint --strict .")).unwrap();
    assert_eq!(
        rehearse(machine(&desk), &edited, false).unwrap().reused,
        ["test"]
    );
    assert!(
        rehearse(machine(&desk), &config, true)
            .unwrap()
            .reused
            .is_empty()
    );
    let failing = parse(FAILING).unwrap();
    rehearse(machine(&desk), &failing, false).unwrap();
    let again = rehearse(machine(&desk), &failing, false).unwrap();
    assert_eq!(again.reused, ["test"]);
    assert_eq!(again.failed.len(), 2);
}

#[test]
fn outside_a_checkout_every_check_runs_every_time() {
    let desk = desk("b", false);
    *desk.tree.borrow_mut() = None;
    let config = parse(PASSING).unwrap();
    rehearse(machine(&desk), &config, false).unwrap();
    assert!(
        rehearse(machine(&desk), &config, false)
            .unwrap()
            .reused
            .is_empty()
    );
    assert_eq!(desk.ran.borrow().len(), 4);
}

#[test]
fn a_verdict_is_recorded_at_the_head_by_the_name_given() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse("").unwrap();
    let at = verdict(
        bench(&forge, &desk),
        "7",
        Verdict::PassWithNotes,
        Some("verifier"),
        None,
        &config,
    );
    assert_eq!(at.unwrap().head, sha("b"));
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Fail,
        None,
        None,
        &config,
    )
    .unwrap();
    let head = "b".repeat(40);
    let written = forge.written.borrow();
    assert_eq!(
        written[0],
        format!(
            "7: <!--\nmergelint-verdict sha={head} verdict=PASS+NOTES by=verifier\n-->\n### ✅ Verdict: PASS+NOTES\n\n`verifier` verified commit `bbbbbbbbbbbb` and found that it holds, with notes that do not block it.\n\n<sub>Written by `mergelint verdict`. This comment is a record: it counts for commit {head} only. A new commit needs a new verdict. `mergelint next` says what is still needed and whose move it is.</sub>\n"
        )
    );
    assert!(written[1].starts_with(&format!(
        "7: <!--\nmergelint-verdict sha={head} verdict=FAIL\n-->\n### ❌ Verdict: FAIL\n\nThe account that wrote this comment verified commit `bbbbbbbbbbbb` and found that it does not hold.\n"
    )));
    assert!(desk.ran.borrow().is_empty());
}

#[test]
fn a_verdict_is_refused_away_from_the_head_or_over_uncommitted_changes() {
    let config = parse("").unwrap();
    let (moved, behind) = (forge("b"), desk("a", true));
    assert!(matches!(
        verdict(
            bench(&moved, &behind),
            "7",
            Verdict::Pass,
            None,
            None,
            &config
        )
        .unwrap_err(),
        CheckError::NotAtHead { .. }
    ));
    let (forge, dirty) = (forge("b"), desk("b", false));
    assert_eq!(
        verdict(
            bench(&forge, &dirty),
            "7",
            Verdict::Pass,
            None,
            None,
            &config
        )
        .unwrap_err(),
        CheckError::Dirty(sha("b"))
    );
    assert!(moved.written.borrow().is_empty() && forge.written.borrow().is_empty());
}

#[test]
fn a_verdict_that_names_the_head_it_verified_needs_no_checkout_of_it() {
    let config = parse("").unwrap();
    let elsewhere = desk("a", false);
    let named = |forge: &Forge, head: &Sha| {
        mergelint_runtime::verdict(
            bench(forge, &elsewhere),
            "7",
            Verdict::Pass,
            Some("verifier"),
            How {
                notes: None,
                whole: false,
                head: Some(head),
            },
            &config,
        )
    };
    let unmoved = forge("b");
    assert_eq!(named(&unmoved, &sha("b")).unwrap().head, sha("b"));
    assert!(unmoved.written.borrow()[0].starts_with(&format!(
        "7: <!--\nmergelint-verdict sha={} verdict=PASS by=verifier\n-->\n",
        "b".repeat(40)
    )));
    let moved = forge("c");
    assert_eq!(
        named(&moved, &sha("b")).unwrap_err(),
        CheckError::NotTheHeadVerified {
            head: sha("c"),
            verified: sha("b"),
        }
    );
    assert!(moved.written.borrow().is_empty());
}

#[test]
fn a_name_that_could_break_a_record_is_refused_before_anything_is_read() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse("").unwrap();
    assert_eq!(
        verdict(
            bench(&forge, &desk),
            "7",
            Verdict::Pass,
            Some("a b"),
            None,
            &config
        )
        .unwrap_err(),
        CheckError::InvalidName("a b".to_owned())
    );
    assert_eq!(
        submit(bench(&forge, &desk), "7", "x verdict=PASS", &config).unwrap_err(),
        CheckError::InvalidName("x verdict=PASS".to_owned())
    );
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_submit_names_the_author_at_the_pull_requests_head() {
    let forge = forge("b");
    let desk = desk("b", true);
    let at = submit(bench(&forge, &desk), "7", "worker", &parse("").unwrap()).unwrap();
    assert_eq!(at.head, sha("b"));
    assert!(forge.written.borrow()[0].starts_with(&format!(
        "7: <!--\nmergelint-submit sha={} by=worker\n-->\n### 📝 Author: `worker`\n\nThe author of this change is the agent named `worker`, not the account that opened it.\n",
        "b".repeat(40)
    )));
}

#[test]
fn a_check_recorded_with_the_authors_name_says_both_in_one_comment() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse(PASSING).unwrap();
    rehearse(machine(&desk), &config, false).unwrap();
    check(
        bench(&forge, &desk),
        "7",
        &config,
        false,
        Told {
            author: Some("worker"),
            ..Told::default()
        },
    )
    .unwrap();
    let head = "b".repeat(40);
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass check=lint\nmergelint-checks sha={head} result=pass check=test\nmergelint-checks sha={head} result=pass\n-->\n### ✅ Checks passed\n"
        )),
        "{}",
        written[0]
    );
    assert!(written[0].contains(
        "| `lint` | `lint .` | ✅ passed (not run again: these exact files had already passed) |\n"
    ));
    assert!(written[0].contains("The author of this change is `worker`.\n"));
    drop(written);
    assert_eq!(
        check(
            bench(&forge, &desk),
            "7",
            &config,
            false,
            Told {
                author: Some("two words"),
                ..Told::default()
            }
        )
        .unwrap_err(),
        CheckError::InvalidName("two words".to_owned())
    );
}

#[test]
fn what_is_written_is_then_completed_with_where_the_change_stands() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let checked = check(
        bench(&forge, &desk),
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    let standing = "it cannot merge yet. Next, the verifier: record a verdict with `mergelint verdict 7 PASS`.";
    assert_eq!(checked.standing.as_deref(), Ok(standing));
    let (written, amended) = (forge.written.borrow(), forge.amended.borrow());
    assert!(!written[0].contains("Where this stands"));
    assert!(
        amended[0].starts_with("7#41: <!--\nmergelint-checks sha="),
        "{}",
        amended[0]
    );
    assert!(
        amended[0].contains(&format!(
            "\n\n**Where this stands, as of this record:** {standing}\n\n<sub>"
        )),
        "{}",
        amended[0]
    );
}

#[test]
fn a_change_with_nothing_left_to_do_is_said_to_be_able_to_merge() {
    let mut forge = forge("b");
    forge.recorded = vec![recorded(RecordKind::Verdict(Verdict::Pass), "b", "c1")];
    let desk = desk("b", true);
    let config = parse("").unwrap();
    let recorded = verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        None,
        &config,
    );
    assert_eq!(recorded.unwrap().standing.as_deref(), Ok("it can merge."));
    assert!(forge.retired.borrow().is_empty());
}

#[test]
fn comments_whose_records_are_all_about_older_commits_are_retired() {
    let mut forge = forge("b");
    forge.recorded = vec![
        recorded(RecordKind::Checks { passed: true }, "a", "old-checks"),
        recorded(RecordKind::Verdict(Verdict::Pass), "a", "old-verdict"),
        recorded(RecordKind::Submitted, "a", "both"),
        recorded(RecordKind::Checks { passed: true }, "b", "both"),
        recorded(RecordKind::Verdict(Verdict::Pass), "b", "new-verdict"),
    ];
    let desk = desk("b", true);
    submit(bench(&forge, &desk), "7", "worker", &parse("").unwrap()).unwrap();
    assert_eq!(*forge.retired.borrow(), ["old-checks", "old-verdict"]);
}

#[test]
fn a_record_stays_written_when_the_forge_cannot_be_read_again() {
    let (forge, desk) = (forge("b"), desk("b", true));
    forge.readable.set(1);
    let checked = check(
        bench(&forge, &desk),
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    assert!(
        checked
            .standing
            .unwrap_err()
            .starts_with("the change could not be read again")
    );
    assert_eq!(forge.written.borrow().len(), 1);
    assert!(forge.amended.borrow().is_empty());
}

#[test]
fn a_verdict_carries_the_verifiers_notes_in_the_same_comment() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse("").unwrap();
    let notes = "Ran `cargo test`: 188 passed.\n\n- tried the new flag\n";
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        Some(notes),
        &config,
    )
    .unwrap();
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with("7: <!--\nmergelint-verdict sha="),
        "{}",
        written[0]
    );
    assert!(
        written[0].contains(
            "found that it holds.\n\n#### What was verified\n\nRan `cargo test`: 188 passed.\n\n- tried the new flag\n\n<sub>"
        ),
        "{}",
        written[0]
    );
    let long = "x".repeat(60_001);
    assert_eq!(
        verdict(
            bench(&forge, &desk),
            "7",
            Verdict::Pass,
            None,
            Some(&long),
            &config
        )
        .unwrap_err(),
        CheckError::NotesTooLong(60_001)
    );
    assert_eq!(written.len(), 1);
}

#[test]
fn what_each_check_printed_is_kept_whether_it_passed_or_failed() {
    let desk = desk("b", false);
    let tried = rehearse(machine(&desk), &parse(FAILING).unwrap(), false).unwrap();
    let passed: Vec<(&str, &str)> = tried
        .passed
        .iter()
        .map(|run| (run.name.as_str(), run.output.as_str()))
        .collect();
    assert_eq!(passed, [("test", "output of test all\n")]);
    assert_eq!(tried.failed.len(), 2);
}

#[derive(Debug)]
struct Doubts;

impl mergelint_ports::Oracle for Doubts {
    fn likelihood(
        &self,
        _: &mergelint_model::Question,
    ) -> Result<mergelint_model::Likelihood, mergelint_ports::OracleError> {
        Ok(mergelint_model::Likelihood::from_probability(0.05).unwrap())
    }
}

fn title(change: &Change) -> String {
    change.title.clone()
}

static ASKING: LazyLock<Ruleset> = LazyLock::new(|| {
    let registry = Registry::with([Plugin {
        name: "sample",
        rules: vec![RuleDefinition {
            name: "clear",
            summary: "The title is clear.",
            options: &[],
            reads: &[],
            judgment: Judgment::Answer(mergelint_engine::Asked {
                ask: "Is the title clear?",
                otherwise: "the title is not clear",
                action: None,
                state: title,
            }),
        }],
        presets: Vec::new(),
    }])
    .unwrap();
    let on = Level {
        rule: RuleId::parse("sample/clear").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    registry.ruleset(&[], &[on]).unwrap()
});

#[test]
fn where_the_change_stands_is_judged_with_the_oracle_as_can_merge_would() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse("").unwrap();
    let asking = |oracle| Bench {
        rules: Some(&ASKING),
        askers: Askers {
            oracle,
            commands: None,
            process: None,
        },
        ..bench(&forge, &desk)
    };
    let doubted = verdict(
        asking(Some(&Doubts)),
        "7",
        Verdict::Pass,
        None,
        None,
        &config,
    )
    .unwrap();
    assert_eq!(
        doubted.standing.as_deref(),
        Ok(
            "it cannot merge yet. Next, the author: change the description so that the answer to \"Is the title clear?\" is yes."
        )
    );
    let unasked = verdict(asking(None), "7", Verdict::Pass, None, None, &config).unwrap();
    assert_eq!(
        unasked.standing.as_deref(),
        Ok("it can merge. `mergelint can-merge 7` shows 1 warning.")
    );
}

#[test]
fn a_read_that_does_not_show_the_new_record_is_not_taken_for_where_the_change_stands() {
    let mut forge = forge("b");
    forge.stale = true;
    forge.recorded = vec![recorded(RecordKind::Checks { passed: true }, "a", "old")];
    let desk = desk("b", true);
    let recorded = verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        None,
        None,
        &parse("").unwrap(),
    );
    assert_eq!(
        recorded.unwrap().standing.unwrap_err(),
        "the forge does not show the new record yet"
    );
    assert_eq!(forge.written.borrow().len(), 1);
    assert!(forge.amended.borrow().is_empty());
    assert!(forge.retired.borrow().is_empty());
}

#[test]
fn the_comment_that_names_the_author_is_never_retired_however_old() {
    let mut forge = forge("b");
    forge.recorded = vec![
        recorded(RecordKind::Submitted, "a", "first-author"),
        recorded(RecordKind::Checks { passed: true }, "a", "old-checks"),
        recorded(RecordKind::Submitted, "a", "author"),
        recorded(RecordKind::Verdict(Verdict::Pass), "b", "verdict"),
    ];
    let desk = desk("b", true);
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        None,
        None,
        &parse("").unwrap(),
    )
    .unwrap();
    assert_eq!(*forge.retired.borrow(), ["first-author", "old-checks"]);
}

#[test]
fn a_record_is_written_even_when_the_rules_cannot_be_resolved() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let unruled = Bench {
        rules: None,
        ..bench(&forge, &desk)
    };
    let checked = check(
        unruled,
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    assert_eq!(
        checked.standing.unwrap_err(),
        "the rules in mergelint.toml could not be resolved"
    );
    assert_eq!(forge.written.borrow().len(), 1);
}

#[test]
fn a_reason_to_wait_is_put_on_one_line_and_cut_short() {
    fn waits(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
        if change.records.len() > 1 {
            Vec::new()
        } else {
            vec![Found::nobody(format!(
                "waiting\n\n## for {}",
                "x".repeat(400)
            ))]
        }
    }
    let registry = Registry::with([Plugin {
        name: "sample",
        rules: vec![RuleDefinition {
            name: "waits",
            summary: "Waits.",
            options: &[],
            reads: &[],
            judgment: Judgment::Facts(waits),
        }],
        presets: Vec::new(),
    }])
    .unwrap();
    let on = Level {
        rule: RuleId::parse("sample/waits").unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let rules = registry.ruleset(&[], &[on]).unwrap();
    let (forge, desk) = (forge("b"), desk("b", true));
    let waiting = Bench {
        rules: Some(&rules),
        ..bench(&forge, &desk)
    };
    let said = verdict(waiting, "7", Verdict::Pass, None, None, &parse("").unwrap())
        .unwrap()
        .standing
        .unwrap();
    assert!(
        said.starts_with("it cannot merge yet: waiting ## for xxx"),
        "{said}"
    );
    assert!(!said.contains('\n'));
    assert_eq!(said.chars().count(), "it cannot merge yet: .".len() + 200);
}

#[test]
fn a_comment_says_how_many_commits_the_change_is_when_it_is_more_than_one() {
    let mut forge = forge("b");
    forge.span = Some(Span {
        base: Some(sha("a")),
        commits: 4,
    });
    let desk = desk("b", true);
    check(
        bench(&forge, &desk),
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        None,
        &parse("").unwrap(),
    )
    .unwrap();
    let written = forge.written.borrow();
    assert!(
        written[0].contains(
            "were run on commit `bbbbbbbbbbbb`, the last of 4 commits since `aaaaaaaaaaaa`, and all of them passed."
        ),
        "{}",
        written[0]
    );
    assert!(
        written[1].contains(
            "`verifier` verified commit `bbbbbbbbbbbb`, the last of 4 commits since `aaaaaaaaaaaa`, and found that it holds."
        ),
        "{}",
        written[1]
    );
}

#[test]
fn a_verdict_that_did_not_verify_does_not_say_verified() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse("").unwrap();
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::CannotRun,
        Some("verifier"),
        None,
        &config,
    )
    .unwrap();
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::NotRun,
        None,
        None,
        &config,
    )
    .unwrap();
    let written = forge.written.borrow();
    assert!(
        written[0].contains(
            "`verifier` could not run what was needed to verify commit `bbbbbbbbbbbb`. This is not a pass.\n"
        ),
        "{}",
        written[0]
    );
    assert!(
        written[1].contains(
            "The account that wrote this comment did not try to verify commit `bbbbbbbbbbbb`. This is not a pass.\n"
        ),
        "{}",
        written[1]
    );
    assert!(!written[0].contains("verified commit"));
}

#[test]
fn a_checks_or_verdict_record_names_the_commit_its_change_runs_since_whenever_that_is_known() {
    let (head, base) = ("b".repeat(40), "a".repeat(40));
    let known = format!(" since={base}");
    for (span, since) in [
        (
            Some(Span {
                base: Some(sha("a")),
                commits: 4,
            }),
            known.as_str(),
        ),
        (
            Some(Span {
                base: Some(sha("a")),
                commits: 1,
            }),
            known.as_str(),
        ),
        (
            Some(Span {
                base: None,
                commits: 3,
            }),
            "",
        ),
        (None, ""),
    ] {
        let mut forge = forge("b");
        forge.span = span;
        let desk = desk("b", true);
        check(
            bench(&forge, &desk),
            "7",
            &parse(PASSING).unwrap(),
            false,
            Told {
                author: Some("worker"),
                ..Told::default()
            },
        )
        .unwrap();
        verdict(
            bench(&forge, &desk),
            "7",
            Verdict::Pass,
            Some("verifier"),
            None,
            &parse("").unwrap(),
        )
        .unwrap();
        let written = forge.written.borrow();
        assert!(
            written[0].starts_with(&format!(
                "7: <!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass check=lint{since} ms=7\nmergelint-checks sha={head} result=pass check=test{since} ms=7\nmergelint-checks sha={head} result=pass{since} ms=14\n-->\n"
            )),
            "{}",
            written[0]
        );
        assert!(
            written[1].starts_with(&format!(
                "7: <!--\nmergelint-verdict sha={head} verdict=PASS by=verifier{since}\n-->\n"
            )),
            "{}",
            written[1]
        );
    }
}

#[test]
fn a_verdict_records_the_depth_the_change_is_asked_for_and_says_what_that_means() {
    const DEPTHS: &str = "[[verify]]\nname = \"none\"\nonly = [\"**/*.lock\"]\n\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read the diff.\"\n\n[[verify]]\nname = \"full\"\n";
    let head = "b".repeat(40);
    for (config, path, depth, says) in [
        (
            DEPTHS,
            "docs/commands.md",
            " depth=light",
            "This change asks to be verified at the depth `light`: Read the diff.\n\n",
        ),
        (
            DEPTHS,
            "src/lib.rs",
            " depth=full",
            "This change asks to be verified at the depth `full`.\n\n",
        ),
        (
            DEPTHS,
            "Cargo.lock",
            " depth=none",
            "No verdict is asked for this change.\n\n",
        ),
        ("", "docs/commands.md", "", ""),
    ] {
        let mut forge = forge("b");
        forge.paths = vec![path.to_owned()];
        let desk = desk("b", true);
        verdict(
            bench(&forge, &desk),
            "7",
            Verdict::Pass,
            Some("verifier"),
            None,
            &parse(config).unwrap(),
        )
        .unwrap();
        let written = forge.written.borrow();
        assert!(
            written[0].starts_with(&format!(
                "7: <!--\nmergelint-verdict sha={head} verdict=PASS by=verifier{depth}\n-->\n### ✅ Verdict: PASS\n\n`verifier` verified commit `bbbbbbbbbbbb` and found that it holds.\n\n{says}<sub>"
            )),
            "{}",
            written[0]
        );
    }
}

fn started_by(name: &str) -> Record {
    Record {
        by: Actor::Agent(name.to_owned()),
        ..recorded(RecordKind::VerifyStarted { from: None }, "b", "earlier")
    }
}

fn start(forge: &Forge, by: &str, take_over: bool) -> Started {
    let desk = desk("b", true);
    verify_start(bench(forge, &desk), "7", by, take_over, &parse("").unwrap()).unwrap()
}

#[test]
fn starting_to_verify_is_recorded_and_holds_when_nobody_else_has_started() {
    let mut forge = forge("b");
    forge.shows_what_was_written = true;
    let started = start(&forge, "verifier-a", false);
    assert_eq!(started.hold, Hold::Yours);
    assert_eq!(
        started
            .standing
            .as_ref()
            .and_then(|standing| standing.as_deref().ok()),
        Some("it cannot merge yet. `verifier-a` has started verifying the head.")
    );
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-verify-start sha={} by=verifier-a\n-->\n### 🔎 Verifying: `verifier-a`\n\n`verifier-a` has started verifying commit `bbbbbbbbbbbb`. Another verifier waits for the verdict, or takes it over once `verifier-a` has stopped.\n\n",
            "b".repeat(40)
        )),
        "{}",
        written[0]
    );
    assert_eq!(written.len(), 1);
}

#[test]
fn a_head_someone_else_is_verifying_is_left_to_them_unless_it_is_taken_over() {
    let mut forge = forge("b");
    forge.shows_what_was_written = true;
    forge.recorded = vec![started_by("verifier-b")];
    assert_eq!(
        start(&forge, "verifier-a", false).hold,
        Hold::Theirs(Actor::Agent("verifier-b".to_owned()))
    );
    assert_eq!(start(&forge, "verifier-b", false).hold, Hold::Yours);
    assert_eq!(start(&forge, "verifier-b", true).hold, Hold::Yours);
    assert!(forge.written.borrow().is_empty());
    assert_eq!(start(&forge, "verifier-a", true).hold, Hold::Yours);
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-verify-start sha={} by=verifier-a from=verifier-b\n-->\n",
            "b".repeat(40)
        )),
        "{}",
        written[0]
    );
    assert!(
        written[0].contains("commit `bbbbbbbbbbbb`, taking it over from `verifier-b`."),
        "{}",
        written[0]
    );
}

#[test]
fn of_two_who_start_at_once_the_one_the_forge_shows_first_holds() {
    let mut forge = forge("b");
    forge.shows_what_was_written = true;
    forge.shown_first = vec![started_by("verifier-b")];
    assert_eq!(
        start(&forge, "verifier-a", false).hold,
        Hold::Theirs(Actor::Agent("verifier-b".to_owned()))
    );
    assert_eq!(forge.written.borrow().len(), 1);
}

#[test]
fn a_start_that_cannot_be_read_back_is_not_taken_for_holding() {
    let mut forge = forge("b");
    forge.stale = true;
    assert_eq!(
        start(&forge, "verifier-a", false).hold,
        Hold::Unconfirmed("the forge does not show the new record yet".to_owned())
    );
    let desk = desk("b", true);
    assert_eq!(
        verify_start(
            bench(&forge, &desk),
            "7",
            "not a name",
            false,
            &parse("").unwrap()
        )
        .unwrap_err(),
        CheckError::InvalidName("not a name".to_owned())
    );
}

#[test]
fn a_check_waits_its_turn_and_takes_a_pass_another_run_made_meanwhile() {
    let desk = desk("b", true);
    *desk.passes_elsewhere_meanwhile.borrow_mut() = vec![(
        "tree-one".to_owned(),
        "lint".to_owned(),
        "lint .".to_owned(),
    )];
    let tried = rehearse(machine(&desk), &parse(PASSING).unwrap(), false).unwrap();
    assert_eq!(tried.reused, ["lint"]);
    assert_eq!(*desk.ran.borrow(), ["test all"]);
    assert_eq!(*desk.waited.borrow(), ["tree-one/lint", "tree-one/test"]);
}

#[test]
fn a_fresh_run_waits_for_nobody() {
    let desk = desk("b", true);
    rehearse(machine(&desk), &parse(PASSING).unwrap(), true).unwrap();
    assert!(desk.waited.borrow().is_empty());
    assert_eq!(*desk.ran.borrow(), ["lint .", "test all"]);
}

#[test]
fn a_start_that_was_written_and_does_not_hold_says_what_is_true_of_it() {
    let mut moved = forge("b");
    moved.shows_what_was_written = true;
    moved.moves_to = Some(sha("c"));
    assert_eq!(
        start(&moved, "verifier-a", false).hold,
        Hold::Void(format!(
            "the head moved to {} while it was being written",
            "c".repeat(40)
        ))
    );
    let mut stranger = forge("b");
    stranger.shows_what_was_written = true;
    stranger.rejects_what_is_written = true;
    assert_eq!(
        start(&stranger, "verifier-a", false).hold,
        Hold::Void("it was written by an account whose records do not count here".to_owned())
    );
    let mut decided = forge("b");
    decided.shows_what_was_written = true;
    decided.shown_last = vec![recorded(RecordKind::Verdict(Verdict::Fail), "b", "v")];
    assert_eq!(
        start(&decided, "verifier-a", false).hold,
        Hold::Void("a verdict was recorded at the head meanwhile".to_owned())
    );
}

#[test]
fn nothing_is_started_on_a_change_that_owes_no_verdict() {
    let mut forge = forge("b");
    forge.recorded = vec![recorded(RecordKind::Verdict(Verdict::Pass), "b", "v")];
    assert_eq!(start(&forge, "verifier-a", false).hold, Hold::NothingOwed);
    assert!(forge.written.borrow().is_empty());
}

fn dock(forge: &Forge) -> Dock<'_> {
    Dock {
        changes: forge,
        records: forge,
        lander: forge,
        askers: Askers {
            oracle: None,
            commands: None,
            process: None,
        },
        rules: &RULES,
    }
}

fn verified_at_head() -> Vec<Record> {
    vec![recorded(RecordKind::Verdict(Verdict::Pass), "b", "v")]
}

#[test]
fn a_change_that_cannot_merge_is_not_landed() {
    let forge = forge("b");
    let landing = land(dock(&forge), "7", Some("lander"), &parse("").unwrap(), None).unwrap();
    assert!(matches!(landing, Landing::Refused(report) if report.blocked()));
    assert!(forge.landed.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_change_that_can_merge_is_landed_at_the_head_that_was_judged_and_says_so() {
    let mut forge = forge("b");
    forge.recorded = verified_at_head();
    let config = parse("[land]\nmethod = \"squash\"\n").unwrap();
    let landing = land(dock(&forge), "7", Some("lander"), &config, None).unwrap();
    assert_eq!(
        landing,
        Landing::Landed {
            head: sha("b"),
            landed_as: sha("e"),
            receipt: Ok(()),
            warned: Report::default()
        }
    );
    assert_eq!(
        *forge.landed.borrow(),
        [format!("7 at {} by Some(\"squash\")", "b".repeat(40))]
    );
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-landed sha={} as={} by=lander\n-->\n### 🚀 Landed\n\n`lander` merged the change at commit `bbbbbbbbbbbb`; it is in its base branch as `eeeeeeeeeeee`. The rules in `mergelint.toml` found nothing that stops it.\n\n",
            "b".repeat(40),
            "e".repeat(40)
        )),
        "{}",
        written[0]
    );
    assert_eq!(written.len(), 1);
}

#[test]
fn a_change_whose_head_is_not_the_one_given_is_neither_judged_nor_landed() {
    let mut forge = forge("b");
    forge.recorded = verified_at_head();
    let counted = Judges(Vec::new(), RefCell::new(0));
    let askers = Askers {
        oracle: None,
        commands: Some(&counted),
        process: None,
    };
    let rules = landing_rules();
    let at = |head: &str| {
        mergelint_runtime::land(
            Dock {
                askers,
                rules: &rules,
                ..dock(&forge)
            },
            "7",
            &parse("").unwrap(),
            Order {
                by: Some("lander"),
                head: Some(&sha(head)),
                ..Order::default()
            },
        )
    };
    assert_eq!(
        at("c").unwrap_err(),
        CheckError::NotTheHeadJudged {
            head: sha("b"),
            judged: sha("c")
        }
    );
    assert_eq!(*counted.1.borrow(), 0);
    assert!(forge.landed.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
    assert!(matches!(at("b").unwrap(), Landing::Landed { head, .. } if head == sha("b")));
    assert_eq!(*counted.1.borrow(), 1);
}

#[test]
fn a_change_whose_branch_is_not_at_the_commit_given_is_neither_judged_nor_landed() {
    let counted = Judges(Vec::new(), RefCell::new(0));
    let rules = landing_rules();
    let onto = |forge: &Forge, named: &str| {
        mergelint_runtime::land(
            Dock {
                askers: Askers {
                    oracle: None,
                    commands: Some(&counted),
                    process: None,
                },
                rules: &rules,
                ..dock(forge)
            },
            "7",
            &parse("").unwrap(),
            Order {
                by: Some("lander"),
                onto: Some(&sha(named)),
                ..Order::default()
            },
        )
    };
    let forge = landing_onto(Some("f"), Some("f"));
    assert_eq!(
        onto(&forge, "c").unwrap_err(),
        CheckError::NotTheBranchJudged {
            branch: "the branch it lands on".to_owned(),
            at: sha("f"),
            named: sha("c")
        }
    );
    let unknown = landing_onto(None, None);
    assert_eq!(
        onto(&unknown, "f").unwrap_err(),
        CheckError::BranchUnknownToCompare {
            branch: "the branch it lands on".to_owned()
        }
    );
    assert_eq!(*counted.1.borrow(), 0);
    assert!(forge.landed.borrow().is_empty() && unknown.landed.borrow().is_empty());
    assert!(forge.written.borrow().is_empty() && unknown.written.borrow().is_empty());
    assert!(matches!(onto(&forge, "f").unwrap(), Landing::Landed { head, .. } if head == sha("b")));
    assert_eq!(*counted.1.borrow(), 1);
}

#[test]
fn a_landing_the_forge_refuses_is_an_error_and_one_it_took_stands_without_its_record() {
    let mut refused = forge("b");
    refused.recorded = verified_at_head();
    refused.lands = false;
    assert_eq!(
        land(dock(&refused), "7", None, &parse("").unwrap(), None).unwrap_err(),
        CheckError::Source(SourceError("the head moved".to_owned()))
    );
    assert!(refused.written.borrow().is_empty());
    let mut unrecorded = forge("b");
    unrecorded.recorded = verified_at_head();
    unrecorded.takes_records = false;
    assert_eq!(
        land(dock(&unrecorded), "7", None, &parse("").unwrap(), None).unwrap(),
        Landing::Landed {
            head: sha("b"),
            landed_as: sha("e"),
            receipt: Err("comments are locked".to_owned()),
            warned: Report::default()
        }
    );
    assert_eq!(
        land(
            dock(&unrecorded),
            "7",
            Some("not a name"),
            &parse("").unwrap(),
            None
        )
        .unwrap_err(),
        CheckError::InvalidName("not a name".to_owned())
    );
}

#[test]
fn a_change_from_somewhere_else_is_neither_landed_nor_marked_ready_nor_read_before() {
    let mut forge = forge("b");
    forge.admits = false;
    forge.readable.set(0);
    assert_eq!(
        land(dock(&forge), "7", None, &parse("").unwrap(), None).unwrap_err(),
        CheckError::Source(SourceError("7 is somewhere else".to_owned()))
    );
    assert!(forge.landed.borrow().is_empty());
    forge.draft = true;
    assert_eq!(
        mergelint_runtime::ready(dock(&forge), "7").unwrap_err(),
        CheckError::Source(SourceError("7 is somewhere else".to_owned()))
    );
    assert!(forge.readied.borrow().is_empty());
}

const BUILDING: &str = "[records]\nreverify = \"since-last-verdict\"\n\n[[verify]]\nname = \"light\"\nonly = [\"docs/**\"]\nask = \"Read the diff.\"\n\n[[verify]]\nname = \"full\"\n";

fn verified_earlier() -> Forge {
    let mut forge = forge("b");
    forge.paths = vec!["src/lib.rs".to_owned(), "docs/commands.md".to_owned()];
    forge.recorded = vec![recorded(RecordKind::Verdict(Verdict::Fail), "a", "v")];
    forge.changed_since = Some(Delta {
        after: sha("a"),
        paths: vec!["docs/commands.md".to_owned()],
        commits: 2,
    });
    forge
}

#[test]
fn a_verdict_after_an_earlier_one_says_which_it_builds_on_and_how_deep_the_rest_was() {
    let (head, earlier) = ("b".repeat(40), "a".repeat(40));
    let forge = verified_earlier();
    let desk = desk("b", true);
    verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        None,
        &parse(BUILDING).unwrap(),
    )
    .unwrap();
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-verdict sha={head} verdict=PASS by=verifier depth=light after={earlier}\n-->\n### ✅ Verdict: PASS\n\n`verifier` verified commit `bbbbbbbbbbbb` and found that it holds.\n\nThis verdict is about what changed since commit `aaaaaaaaaaaa`, 2 commits, and builds on the verdict recorded there. It was asked for at the depth `light`: Read the diff.\n\n<sub>"
        )),
        "{}",
        written[0]
    );
}

#[test]
fn a_verdict_is_not_recorded_when_the_forge_cannot_say_what_changed_since_the_last_one() {
    let mut forge = verified_earlier();
    forge.cannot_say_what_changed = true;
    let desk = desk("b", true);
    let refused = verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        None,
        &parse(BUILDING).unwrap(),
    )
    .unwrap_err();
    assert_eq!(refused.to_string(), "the forge did not answer");
    assert!(forge.written.borrow().is_empty());
    mergelint_runtime::verdict(
        bench(&forge, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        How {
            notes: None,
            whole: true,
            head: None,
        },
        &parse(BUILDING).unwrap(),
    )
    .unwrap();
    assert!(forge.written.borrow()[0].contains("verdict=PASS by=verifier depth=full\n"));
}

#[test]
fn a_verdict_is_about_the_whole_change_when_asked_so_or_when_nothing_was_verified_before() {
    let head = "b".repeat(40);
    let whole =
        format!("7: <!--\nmergelint-verdict sha={head} verdict=PASS by=verifier depth=full\n-->\n");
    let desk = desk("b", true);
    let asked_whole = verified_earlier();
    mergelint_runtime::verdict(
        bench(&asked_whole, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        How {
            notes: None,
            whole: true,
            head: None,
        },
        &parse(BUILDING).unwrap(),
    )
    .unwrap();
    assert!(asked_whole.written.borrow()[0].starts_with(&whole));
    assert!(asked_whole.asked_since.borrow().is_empty());
    let mut unrelated = verified_earlier();
    unrelated.changed_since = None;
    let mut unverified = verified_earlier();
    unverified.recorded = vec![recorded(RecordKind::Verdict(Verdict::NotRun), "a", "v")];
    for forge in [unrelated, unverified] {
        verdict(
            bench(&forge, &desk),
            "7",
            Verdict::Pass,
            Some("verifier"),
            None,
            &parse(BUILDING).unwrap(),
        )
        .unwrap();
        assert!(forge.written.borrow()[0].starts_with(&whole));
    }
    let off = verified_earlier();
    let depths_only = BUILDING.replace(
        "reverify = \"since-last-verdict\"",
        "prefix = \"mergelint\"",
    );
    verdict(
        bench(&off, &desk),
        "7",
        Verdict::Pass,
        Some("verifier"),
        None,
        &parse(&depths_only).unwrap(),
    )
    .unwrap();
    assert!(off.written.borrow()[0].starts_with(&whole));
    assert!(off.asked_since.borrow().is_empty());
}

#[test]
fn a_verifier_who_starts_is_told_what_changed_since_the_last_verdict() {
    let forge = verified_earlier();
    let desk = desk("b", true);
    let started = verify_start(
        bench(&forge, &desk),
        "7",
        "verifier-a",
        false,
        &parse(BUILDING).unwrap(),
    )
    .unwrap();
    let since = started.wanted.since.unwrap();
    assert_eq!(
        (
            since.after,
            since.commits,
            since.depth.as_deref(),
            since.ask.as_deref()
        ),
        (sha("a"), 2, Some("light"), Some("Read the diff."))
    );
    assert_eq!(started.wanted.depth.as_deref(), Some("full"));
    let written = forge.written.borrow();
    assert!(
        written[0].contains(
            "This verification is about what changed since commit `aaaaaaaaaaaa`, 2 commits, and builds on the verdict recorded there. It is asked for at the depth `light`: Read the diff.\n\n"
        ),
        "{}",
        written[0]
    );
}

const CARRYING: &str = "[checks.lint]\nrun = \"lint .\"\n\n[records]\ncarry = \"same-patch\"\n";

fn based(record: Record, base: &str) -> Record {
    Record {
        scope: Scope {
            since: Some(sha(base)),
            ..record.scope.clone()
        },
        ..record
    }
}

fn replacing_record(record: Record, earlier: &str) -> Record {
    Record {
        scope: Scope {
            replaces: Some(sha(earlier)),
            ..record.scope.clone()
        },
        ..record
    }
}

fn replacing(forge: &Forge, desk: &Desk, replaces: Option<&Sha>) -> (Checked, String) {
    let checked = check(
        bench(forge, desk),
        "7",
        &parse(CARRYING).unwrap(),
        false,
        Told {
            author: None,
            replaces,
            only: None,
            outside: false,
        },
    )
    .unwrap();
    let written = forge.written.borrow()[0]
        .lines()
        .find(|line| line.starts_with("mergelint-checks ") && !line.contains(" check="))
        .unwrap()
        .to_owned();
    (checked, written)
}

fn rebased() -> Forge {
    let mut forge = forge("b");
    forge.span = Some(Span {
        base: Some(sha("a")),
        commits: 2,
    });
    forge.recorded = vec![based(
        recorded(RecordKind::Verdict(Verdict::Pass), "c", "v"),
        "d",
    )];
    forge
}

fn replays_to(tree: &str) -> Desk {
    let mut desk = desk("b", true);
    desk.replayed = Ok(tree.to_owned());
    desk
}

#[test]
fn a_head_is_recorded_as_replacing_a_commit_only_when_that_change_replays_to_exactly_its_commit() {
    let (head, base, earlier, base_then) = (
        "b".repeat(40),
        "a".repeat(40),
        "c".repeat(40),
        "d".repeat(40),
    );
    let desk = replays_to("tree-one");
    let (checked, written) = replacing(&rebased(), &desk, Some(&sha("c")));
    assert_eq!(checked.replaced, Some(Ok(sha("c"))));
    assert_eq!(
        written,
        format!("mergelint-checks sha={head} result=pass since={base} replaces={earlier} ms=7")
    );
    assert_eq!(
        *desk.replays_asked.borrow(),
        [format!("{earlier} since {base_then} onto {base}")]
    );
    let (found_alone, written) = replacing(&rebased(), &desk, None);
    assert_eq!(found_alone.replaced, Some(Ok(sha("c"))));
    assert!(
        written.ends_with(&format!(" replaces={earlier}")),
        "{written}"
    );
}

#[test]
fn what_a_replay_is_compared_with_is_the_head_commit_and_not_the_files_on_disk() {
    let earlier = sha("c");
    let mut on_disk_only = replays_to("tree-one");
    on_disk_only.committed = "tree-committed".to_owned();
    assert_eq!(
        replacing(&rebased(), &on_disk_only, Some(&earlier))
            .0
            .replaced,
        Some(Err((
            earlier.clone(),
            format!(
                "{earlier} replayed on {} does not give the files of this head",
                sha("a")
            )
        )))
    );
    let mut committed = replays_to("tree-committed");
    committed.committed = "tree-committed".to_owned();
    assert_eq!(
        replacing(&rebased(), &committed, Some(&earlier)).0.replaced,
        Some(Ok(earlier))
    );
}

#[test]
fn a_head_that_is_not_the_change_replayed_is_not_recorded_as_replacing_anything() {
    let (head, base, earlier) = ("b".repeat(40), "a".repeat(40), sha("c"));
    let plain = format!("mergelint-checks sha={head} result=pass since={base} ms=7");
    let differs = replays_to("another-tree");
    let (checked, written) = replacing(&rebased(), &differs, Some(&earlier));
    assert_eq!(
        checked.replaced,
        Some(Err((
            earlier.clone(),
            format!("{earlier} replayed on {base} does not give the files of this head")
        )))
    );
    assert_eq!(written, plain);
    let (unasked, written) = replacing(&rebased(), &differs, None);
    assert_eq!(unasked.replaced, None);
    assert_eq!(
        written,
        format!("mergelint-checks sha={head} result=pass since={base}"),
        "the second run takes the pass the first remembered, so it took no time"
    );
    assert_eq!(
        replacing(&rebased(), &desk("b", true), Some(&earlier))
            .0
            .replaced,
        Some(Err((
            earlier.clone(),
            format!("{earlier} does not apply cleanly on {base}")
        )))
    );
    let mut elsewhere = desk("b", true);
    elsewhere.replayed = Err(Unreplayed::Missing(sha("d")));
    assert_eq!(
        replacing(&rebased(), &elsewhere, Some(&earlier)).0.replaced,
        Some(Err((
            earlier.clone(),
            format!(
                "{earlier} could not be replayed here: {} is not in this checkout",
                sha("d")
            )
        )))
    );
    let same = replays_to("tree-one");
    let mut baseless = rebased();
    baseless.span = None;
    assert_eq!(
        replacing(&baseless, &same, Some(&earlier)).0.replaced,
        Some(Err((
            earlier.clone(),
            "the forge does not say what this change is based on".to_owned()
        )))
    );
    assert_eq!(
        replacing(&rebased(), &same, Some(&sha("b"))).0.replaced,
        Some(Err((sha("b"), "that is this head itself".to_owned())))
    );
    let off = check(
        bench(&rebased(), &same),
        "7",
        &parse(PASSING).unwrap(),
        false,
        Told::default(),
    )
    .unwrap();
    assert_eq!(off.replaced, None);
}

#[test]
fn the_base_of_a_replay_is_the_one_the_verdict_names_and_no_other_record_is_asked() {
    let earlier = sha("c");
    let same = replays_to("tree-one");
    let mut unsaid = rebased();
    unsaid.recorded = vec![
        based(recorded(RecordKind::Checks { passed: true }, "c", "k"), "d"),
        recorded(RecordKind::Verdict(Verdict::Pass), "c", "v"),
    ];
    assert_eq!(
        replacing(&unsaid, &same, Some(&earlier)).0.replaced,
        Some(Err((
            earlier.clone(),
            format!("the verdict at {earlier} does not say what the change was based on")
        )))
    );
    let mut unverified = rebased();
    unverified.recorded = vec![based(
        recorded(RecordKind::Checks { passed: true }, "c", "k"),
        "d",
    )];
    assert_eq!(
        replacing(&unverified, &same, Some(&earlier)).0.replaced,
        Some(Err((
            earlier,
            "no verdict was recorded there, nor at a commit it replaces".to_owned()
        )))
    );
    assert!(same.replays_asked.borrow().is_empty());
}

#[test]
fn a_head_rebased_twice_is_found_to_replace_the_commit_that_was_verified() {
    let (base, verified, base_then) = ("a".repeat(40), "e".repeat(40), "d".repeat(40));
    let mut twice = rebased();
    twice.recorded = vec![
        based(recorded(RecordKind::Verdict(Verdict::Pass), "e", "v"), "d"),
        replacing_record(
            based(recorded(RecordKind::Checks { passed: true }, "c", "k"), "f"),
            "e",
        ),
    ];
    let desk = replays_to("tree-one");
    let (checked, written) = replacing(&twice, &desk, Some(&sha("c")));
    assert_eq!(checked.replaced, Some(Ok(sha("e"))));
    assert!(
        written.ends_with(&format!(" replaces={verified} ms=7")),
        "{written}"
    );
    assert_eq!(
        *desk.replays_asked.borrow(),
        [format!("{verified} since {base_then} onto {base}")]
    );
}

#[derive(Debug)]
struct Judges(Vec<Found>, RefCell<usize>);

impl mergelint_ports::RuleCommand for Judges {
    fn judge(
        &self,
        _: &RuleId,
        _: &str,
        _: &mergelint_model::Brief<'_>,
    ) -> Result<Vec<Found>, String> {
        *self.1.borrow_mut() += 1;
        Ok(self.0.clone())
    }
}

fn landing_rules() -> Ruleset {
    let mut registry = Registry::with([Plugin {
        name: "sample",
        rules: vec![RuleDefinition {
            name: "verified",
            summary: "Someone verified the head.",
            options: &[],
            reads: &[],
            judgment: Judgment::Facts(verified),
        }],
        presets: Vec::new(),
    }])
    .unwrap();
    registry
        .declare(&mergelint_model::DeclaredRule {
            id: RuleId::parse("team/merged").unwrap(),
            summary: "It compiles merged.".to_owned(),
            severity: Severity::Error,
            when: Vec::new(),
            demand: mergelint_model::Demand::Command {
                run: "judge".to_owned(),
                runs: mergelint_model::Runs::EveryJudgment,
            },
        })
        .unwrap();
    let on = |rule: &str| Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    registry
        .ruleset(&[], &[on("sample/verified"), on("team/merged")])
        .unwrap()
}

#[derive(Debug)]
struct Meanwhile<'a> {
    forge: &'a Forge,
    comment: &'a str,
    body: Option<&'a str>,
    acts: Cell<usize>,
    seen: RefCell<Vec<String>>,
}

impl<'a> Meanwhile<'a> {
    fn acting(forge: &'a Forge, comment: &'a str, body: Option<&'a str>, acts: usize) -> Self {
        Self {
            forge,
            comment,
            body,
            acts: Cell::new(acts),
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl mergelint_ports::RuleCommand for Meanwhile<'_> {
    fn judge(
        &self,
        _: &RuleId,
        _: &str,
        brief: &mergelint_model::Brief<'_>,
    ) -> Result<Vec<Found>, String> {
        self.seen.borrow_mut().push(brief.body.to_owned());
        if self.acts.get() == 0 {
            return Ok(Vec::new());
        }
        self.acts.set(self.acts.get() - 1);
        self.forge
            .write("7", self.comment)
            .map_err(|error| error.to_string())?;
        if let Some(body) = self.body {
            *self.forge.body.borrow_mut() = body.to_owned();
        }
        Ok(Vec::new())
    }
}

fn not_failed(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
    let failed = change
        .records
        .iter()
        .rev()
        .find(|record| record.sha == change.head && matches!(record.kind, RecordKind::Verdict(_)))
        .is_some_and(|record| record.kind == RecordKind::Verdict(Verdict::Fail));
    if failed {
        vec![Found::author(
            "the newest verdict is FAIL".to_owned(),
            "fix what it found",
        )]
    } else {
        Vec::new()
    }
}

fn reasoned(change: &Change) -> String {
    change.body.clone()
}

#[derive(Debug)]
struct Counts(RefCell<Vec<String>>);

impl mergelint_ports::Oracle for Counts {
    fn likelihood(
        &self,
        question: &mergelint_model::Question,
    ) -> Result<mergelint_model::Likelihood, mergelint_ports::OracleError> {
        self.0.borrow_mut().push(question.state.clone());
        Ok(mergelint_model::Likelihood::from_probability(0.95).unwrap())
    }
}

fn rules_left_for_landing(runs: mergelint_model::Runs) -> Ruleset {
    let mut registry = Registry::with([Plugin {
        name: "sample",
        rules: vec![
            RuleDefinition {
                name: "not-failed",
                summary: "The newest verdict at the head is not FAIL.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(not_failed),
            },
            RuleDefinition {
                name: "reasoned",
                summary: "The description gives a reason.",
                options: &[],
                reads: &[],
                judgment: Judgment::Answer(mergelint_engine::Asked {
                    ask: "Does it give a reason?",
                    otherwise: "it gives no reason",
                    action: None,
                    state: reasoned,
                }),
            },
        ],
        presets: Vec::new(),
    }])
    .unwrap();
    registry
        .declare(&mergelint_model::DeclaredRule {
            id: RuleId::parse("team/merged").unwrap(),
            summary: "It compiles merged.".to_owned(),
            severity: Severity::Error,
            when: Vec::new(),
            demand: mergelint_model::Demand::Command {
                run: "judge".to_owned(),
                runs,
            },
        })
        .unwrap();
    let on = |rule: &str| Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    registry
        .ruleset(
            &[],
            &[
                on("sample/not-failed"),
                on("sample/reasoned"),
                on("team/merged"),
            ],
        )
        .unwrap()
}

fn landed_while(
    forge: &Forge,
    comment: &str,
    body: Option<&str>,
    asked: &Counts,
    config: &str,
) -> Result<Landing, CheckError> {
    landing_while(
        &Meanwhile::acting(forge, comment, body, 1),
        asked,
        config,
        mergelint_model::Runs::AtLanding,
    )
}

fn landing_while(
    meanwhile: &Meanwhile<'_>,
    asked: &Counts,
    config: &str,
    runs: mergelint_model::Runs,
) -> Result<Landing, CheckError> {
    land(
        Dock {
            askers: Askers {
                oracle: Some(asked),
                commands: Some(meanwhile),
                process: None,
            },
            rules: &rules_left_for_landing(runs),
            ..dock(meanwhile.forge)
        },
        "7",
        Some("lander"),
        &parse(config).unwrap(),
        None,
    )
}

#[test]
fn a_verdict_recorded_while_the_rules_left_for_land_run_is_judged_before_anything_lands() {
    let head = "b".repeat(40);
    let forge = Forge {
        shows_what_was_written: true,
        ..forge("b")
    };
    let asked = Counts(RefCell::new(Vec::new()));
    let refused = landed_while(
        &forge,
        &format!("<!--\nmergelint-verdict sha={head} verdict=FAIL by=reviewer\n-->"),
        None,
        &asked,
        "",
    )
    .unwrap();
    assert!(
        matches!(&refused, Landing::Refused(report) if report.findings.iter().any(|finding| finding.message == "the newest verdict is FAIL")),
        "{refused:?}"
    );
    assert!(forge.landed.borrow().is_empty());
    assert_eq!(asked.0.borrow().len(), 1);
}

#[test]
fn a_change_lands_with_the_records_and_description_it_has_once_the_rules_left_for_land_ran() {
    let head = "b".repeat(40);
    let mut forge = Forge {
        shows_what_was_written: true,
        ..forge("b")
    };
    forge.recorded = verified_at_head();
    *forge.body.borrow_mut() = "Before.".to_owned();
    let asked = Counts(RefCell::new(Vec::new()));
    let landed = landed_while(
        &forge,
        &format!("<!--\nmergelint-verdict sha={head} verdict=PASS by=second\n-->"),
        Some("After."),
        &asked,
        "[land]\nmessage = \"records\"\n",
    )
    .unwrap();
    assert!(matches!(landed, Landing::Landed { .. }), "{landed:?}");
    assert_eq!(*asked.0.borrow(), ["Before.", "After."]);
    assert_eq!(
        *forge.messages.borrow(),
        [Some(format!(
            "Mergelint-Record: mergelint-verdict sha={head} verdict=PASS by=second"
        ))]
    );
}

#[test]
fn a_rule_command_whose_input_changed_while_the_commands_ran_runs_again_on_what_the_change_became()
{
    for runs in [
        mergelint_model::Runs::AtLanding,
        mergelint_model::Runs::EveryJudgment,
    ] {
        let mut forge = Forge {
            shows_what_was_written: true,
            ..forge("b")
        };
        forge.recorded = verified_at_head();
        *forge.body.borrow_mut() = "Implemented by one model.".to_owned();
        let asked = Counts(RefCell::new(Vec::new()));
        let meanwhile = Meanwhile::acting(
            &forge,
            "a comment",
            Some("Implemented by another model."),
            1,
        );
        let landed = landing_while(&meanwhile, &asked, "", runs).unwrap();
        assert!(
            matches!(landed, Landing::Landed { .. }),
            "{runs:?}: {landed:?}"
        );
        assert_eq!(
            *meanwhile.seen.borrow(),
            ["Implemented by one model.", "Implemented by another model."],
            "{runs:?}"
        );
    }
}

#[derive(Debug)]
struct Writes(Result<String, String>, RefCell<Vec<(String, Vec<String>)>>);

impl mergelint_ports::MessageCommand for Writes {
    fn message(
        &self,
        _: &str,
        brief: &mergelint_model::Brief<'_>,
        trailers: &[String],
    ) -> Result<String, String> {
        self.1
            .borrow_mut()
            .push((brief.body.to_owned(), trailers.to_vec()));
        self.0.clone()
    }
}

#[test]
fn a_message_command_writes_the_message_from_the_change_as_it_lands_and_the_records_follow_it() {
    let head = "b".repeat(40);
    let landing = |writes: &Writes| {
        let mut forge = Forge {
            shows_what_was_written: true,
            ..forge("b")
        };
        forge.recorded = verified_at_head();
        *forge.body.borrow_mut() = "Before.".to_owned();
        let asked = Counts(RefCell::new(Vec::new()));
        let verdict =
            format!("<!--\nmergelint-verdict sha={head} verdict=PASS+NOTES by=second\n-->");
        let meanwhile = Meanwhile::acting(&forge, &verdict, Some("After."), 1);
        let landed = mergelint_runtime::land(
            Dock {
                askers: Askers {
                    oracle: Some(&asked),
                    commands: Some(&meanwhile),
                    process: None,
                },
                rules: &rules_left_for_landing(mergelint_model::Runs::AtLanding),
                ..dock(&forge)
            },
            "7",
            &parse("").unwrap(),
            Order {
                by: Some("lander"),
                message: Some(Wording::Command {
                    run: "write the message",
                    by: writes,
                }),
                ..Order::default()
            },
        );
        let messages = forge.messages.borrow().clone();
        (landed, messages)
    };
    let trailer =
        format!("Mergelint-Record: mergelint-verdict sha={head} verdict=PASS+NOTES by=second");
    let writes = Writes(
        Ok("fix: stop the flicker\n\nTeam-Verdict: PASS+NOTES\n".to_owned()),
        RefCell::new(Vec::new()),
    );
    let (landed, messages) = landing(&writes);
    assert!(matches!(landed, Ok(Landing::Landed { .. })), "{landed:?}");
    assert_eq!(
        *writes.1.borrow(),
        [("After.".to_owned(), vec![trailer.clone()])]
    );
    assert_eq!(
        messages,
        [Some(format!("Team-Verdict: PASS+NOTES\n{trailer}"))]
    );
    for (wrote, reason) in [
        (
            Err("it exited with 1".to_owned()),
            "it exited with 1".to_owned(),
        ),
        (
            Ok("\nIt flickered.\n".to_owned()),
            "it printed a message that cannot be landed with: its first line, the title, is empty"
                .to_owned(),
        ),
    ] {
        let fails = Writes(wrote, RefCell::new(Vec::new()));
        let (refused, messages) = landing(&fails);
        assert_eq!(refused.unwrap_err(), CheckError::MessageCommand(reason));
        assert!(messages.is_empty(), "nothing is landed");
    }
}

#[test]
fn a_message_command_is_not_run_for_a_change_that_cannot_merge_or_lands_by_rebase() {
    let writes = Writes(
        Ok("fix: stop the flicker\n".to_owned()),
        RefCell::new(Vec::new()),
    );
    let order = Order {
        by: Some("lander"),
        message: Some(Wording::Command {
            run: "write the message",
            by: &writes,
        }),
        ..Order::default()
    };
    let unverified = forge("b");
    let refused =
        mergelint_runtime::land(dock(&unverified), "7", &parse("").unwrap(), order).unwrap();
    assert!(matches!(refused, Landing::Refused(_)), "{refused:?}");
    let mut verified = forge("b");
    verified.recorded = verified_at_head();
    assert_eq!(
        mergelint_runtime::land(
            dock(&verified),
            "7",
            &parse("[land]\nmethod = \"rebase\"\n").unwrap(),
            order,
        )
        .unwrap_err(),
        CheckError::MessageWithRebase
    );
    assert!(writes.1.borrow().is_empty());
    assert!(unverified.landed.borrow().is_empty() && verified.landed.borrow().is_empty());
}

#[test]
fn a_change_that_changes_again_while_its_commands_run_once_more_lands_nothing() {
    let mut forge = forge("b");
    forge.recorded = verified_at_head();
    let asked = Counts(RefCell::new(Vec::new()));
    let meanwhile = Meanwhile::acting(&forge, "a comment", None, usize::MAX);
    assert_eq!(
        landing_while(&meanwhile, &asked, "", mergelint_model::Runs::AtLanding).unwrap_err(),
        CheckError::ChangedWhileJudged {
            changed: vec!["records"]
        }
    );
    assert_eq!(meanwhile.seen.borrow().len(), 2);
    assert!(forge.landed.borrow().is_empty());
}

#[test]
fn a_change_that_changed_into_one_that_cannot_merge_is_refused_without_running_its_commands_again()
{
    let head = "b".repeat(40);
    let forge = Forge {
        shows_what_was_written: true,
        ..forge("b")
    };
    let asked = Counts(RefCell::new(Vec::new()));
    let failed = format!("<!--\nmergelint-verdict sha={head} verdict=FAIL by=reviewer\n-->");
    let meanwhile = Meanwhile::acting(&forge, &failed, None, 1);
    let refused = landing_while(&meanwhile, &asked, "", mergelint_model::Runs::AtLanding).unwrap();
    assert!(matches!(refused, Landing::Refused(_)), "{refused:?}");
    assert_eq!(meanwhile.seen.borrow().len(), 1);
}

#[test]
fn a_change_no_rule_command_judges_is_read_once_before_it_lands() {
    let mut forge = forge("b");
    forge.recorded = verified_at_head();
    forge.readable.set(1);
    let landed = land(dock(&forge), "7", Some("lander"), &parse("").unwrap(), None).unwrap();
    assert!(matches!(landed, Landing::Landed { .. }), "{landed:?}");
}

#[test]
fn land_reads_what_changed_since_the_last_verdict_as_can_merge_does() {
    let rules = RULES.clone().building_on_verdicts(true);
    let config = parse(BUILDING).unwrap();
    let forge = verified_earlier();
    let landing = land(
        Dock {
            rules: &rules,
            ..dock(&forge)
        },
        "7",
        None,
        &config,
        None,
    )
    .unwrap();
    assert!(matches!(landing, Landing::Refused(_)), "{landing:?}");
    assert_eq!(*forge.asked_since.borrow(), ["a".repeat(40)]);
    let mut silent = verified_earlier();
    silent.cannot_say_what_changed = true;
    let refused = land(
        Dock {
            rules: &rules,
            ..dock(&silent)
        },
        "7",
        None,
        &config,
        None,
    )
    .unwrap_err();
    assert_eq!(refused.to_string(), "the forge did not answer");
    assert!(silent.landed.borrow().is_empty());
}

#[test]
fn a_head_that_moves_while_the_rules_left_for_land_run_lands_nothing() {
    let forge = Forge {
        moves_to: Some(sha("c")),
        ..forge("b")
    };
    let asked = Counts(RefCell::new(Vec::new()));
    assert_eq!(
        landed_while(&forge, "a comment", None, &asked, "").unwrap_err(),
        CheckError::MovedWhileJudged {
            judged: sha("b"),
            head: sha("c")
        }
    );
    assert!(forge.landed.borrow().is_empty());
}

fn landing_onto(before: Option<&str>, after: Option<&str>) -> Forge {
    let mut forge = forge("b");
    forge.recorded = verified_at_head();
    forge.onto = (before.map(sha), after.map(sha));
    forge
}

#[test]
fn a_branch_that_moves_or_cannot_be_read_while_the_rules_left_for_land_run_lands_nothing() {
    let asked = Counts(RefCell::new(Vec::new()));
    let moved = landing_onto(Some("f"), Some("c"));
    assert_eq!(
        landed_while(&moved, "a comment", None, &asked, "").unwrap_err(),
        CheckError::BranchMovedWhileJudged {
            branch: "the branch it lands on".to_owned(),
            was: sha("f"),
            is: sha("c")
        }
    );
    assert!(moved.landed.borrow().is_empty());
    let unread = landing_onto(Some("f"), None);
    assert_eq!(
        landed_while(&unread, "a comment", None, &asked, "").unwrap_err(),
        CheckError::BranchUnknownWhileJudged {
            branch: "the branch it lands on".to_owned()
        }
    );
    assert!(unread.landed.borrow().is_empty());
    let kept = landing_onto(Some("f"), Some("f"));
    let landed = landed_while(&kept, "a comment", None, &asked, "").unwrap();
    assert!(matches!(landed, Landing::Landed { .. }), "{landed:?}");
}

#[test]
fn a_change_whose_branch_is_at_a_commit_the_forge_does_not_name_runs_no_rule_command_and_lands_only_without_one()
 {
    let unknown = landing_onto(None, None);
    let judges = Judges(Vec::new(), RefCell::new(0));
    let rules = landing_rules();
    assert_eq!(
        land(
            Dock {
                askers: Askers {
                    oracle: None,
                    commands: Some(&judges),
                    process: None,
                },
                rules: &rules,
                ..dock(&unknown)
            },
            "7",
            Some("lander"),
            &parse("").unwrap(),
            None,
        )
        .unwrap_err(),
        CheckError::BranchUnknown {
            branch: "the branch it lands on".to_owned()
        }
    );
    assert_eq!(*judges.1.borrow(), 0);
    assert!(unknown.landed.borrow().is_empty());
    let landed = land(
        dock(&unknown),
        "7",
        Some("lander"),
        &parse("").unwrap(),
        None,
    )
    .unwrap();
    assert!(matches!(landed, Landing::Landed { .. }), "{landed:?}");
}

#[test]
fn land_runs_the_commands_rules_name_and_lands_nothing_they_stop() {
    let rules = landing_rules();
    let mut forge = forge("b");
    forge.recorded = verified_at_head();
    let stops = Judges(
        vec![Found::author(
            "it does not compile merged".to_owned(),
            "fix it",
        )],
        RefCell::new(0),
    );
    let refused = land(
        Dock {
            askers: Askers {
                oracle: None,
                commands: Some(&stops),
                process: None,
            },
            rules: &rules,
            ..dock(&forge)
        },
        "7",
        Some("lander"),
        &parse("").unwrap(),
        None,
    )
    .unwrap();
    assert!(
        matches!(&refused, Landing::Refused(report) if report.findings.iter().any(|finding| finding.message == "it does not compile merged")),
        "{refused:?}"
    );
    assert!(forge.landed.borrow().is_empty());
    assert_eq!(*stops.1.borrow(), 1);
    let passes = Judges(Vec::new(), RefCell::new(0));
    let landed = land(
        Dock {
            askers: Askers {
                oracle: None,
                commands: Some(&passes),
                process: None,
            },
            rules: &rules,
            ..dock(&forge)
        },
        "7",
        Some("lander"),
        &parse("").unwrap(),
        None,
    )
    .unwrap();
    assert!(matches!(landed, Landing::Landed { .. }), "{landed:?}");
    assert_eq!(*passes.1.borrow(), 1);
}

#[test]
fn checks_named_with_only_run_alone_and_each_is_recorded_on_its_own_line() {
    let config = parse(
        "[checks.rust]\nrun = \"cargo test\"\n\n[checks.mac-ui]\nrun = \"broken screens\"\nwhen = { paths = [\"ui/**\"] }\n",
    )
    .unwrap();
    let head = "b".repeat(40);
    let ui = Forge {
        paths: vec!["ui/home.tsx".to_owned()],
        ..forge("b")
    };
    let mac = desk("b", true);
    let both = ["rust".to_owned(), "mac-ui".to_owned()];
    let checked = check(
        bench(&ui, &mac),
        "7",
        &config,
        true,
        Told {
            only: Some(&both[1..]),
            ..Told::default()
        },
    )
    .unwrap();
    assert_eq!(*mac.ran.borrow(), ["broken screens"]);
    assert_eq!(checked.tried.failed.len(), 1);
    let written = ui.written.borrow();
    assert!(
        written[0].contains(&format!("mergelint-checks sha={head} result=fail check=mac-ui ms=7\n"))
            && !written[0].contains("check=rust")
            && written[0].contains("Only the checks named below were run on commit `bbbbbbbbbbbb`, as asked, and 1 of 1 failed.")
            && written[0].contains("| `mac-ui` | `broken screens` | ❌ failed in <1s |")
            && !written[0].contains("| `rust` |"),
        "{}",
        written[0]
    );
    drop(written);
    let linux = desk("b", true);
    check(
        bench(&ui, &linux),
        "7",
        &config,
        true,
        Told {
            only: Some(&both),
            ..Told::default()
        },
    )
    .unwrap();
    let second = ui.written.borrow()[1].clone();
    assert!(second.contains(&format!(
        "mergelint-checks sha={head} result=fail check=mac-ui ms=7\nmergelint-checks sha={head} result=pass check=rust ms=7\n"
    )), "{second}");
    let docs = Forge {
        paths: vec!["docs/guide.md".to_owned()],
        ..forge("b")
    };
    let idle = desk("b", true);
    assert_eq!(
        mergelint_runtime::check(
            bench(&docs, &idle),
            "7",
            &config,
            true,
            Told {
                only: Some(&both[1..]),
                ..Told::default()
            },
        )
        .unwrap(),
        Checking::NothingToRun(vec!["mac-ui".to_owned()])
    );
    let unknown = ["ios".to_owned()];
    assert_eq!(
        check(
            bench(&docs, &idle),
            "7",
            &config,
            true,
            Told {
                only: Some(&unknown),
                ..Told::default()
            },
        )
        .unwrap_err(),
        CheckError::UnknownCheck("ios".to_owned())
    );
    assert!(idle.ran.borrow().is_empty() && docs.written.borrow().is_empty());
}

#[test]
fn checks_named_with_only_are_never_recorded_as_replacing_an_earlier_commit() {
    let forge = rebased();
    let desk = replays_to("tree-one");
    let config = parse(CARRYING).unwrap();
    let only: Vec<String> = config
        .checks
        .iter()
        .map(|check| check.name.clone())
        .collect();
    let checked = check(
        bench(&forge, &desk),
        "7",
        &config,
        false,
        Told {
            only: Some(&only),
            ..Told::default()
        },
    )
    .unwrap();
    assert_eq!(checked.replaced, None);
    assert!(desk.replays_asked.borrow().is_empty());
    assert!(!forge.written.borrow()[0].contains("replaces="));
}

#[test]
fn a_draft_is_marked_ready_only_when_nothing_the_author_or_a_verifier_owes_is_left() {
    fn drafted(change: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
        if change.proposed.draft {
            vec![Found::author("still a draft".to_owned(), "mark it ready").after_the_rest()]
        } else {
            Vec::new()
        }
    }
    fn waiting(_: &Change, _: &Options, _: &Wanted) -> Vec<Found> {
        vec![Found::nobody("CI has not started".to_owned())]
    }
    let registry = Registry::with([Plugin {
        name: "sample",
        rules: vec![
            RuleDefinition {
                name: "verified",
                summary: "Someone verified the head.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(verified),
            },
            RuleDefinition {
                name: "drafted",
                summary: "Not a draft.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(drafted),
            },
            RuleDefinition {
                name: "waiting",
                summary: "CI ran.",
                options: &[],
                reads: &[],
                judgment: Judgment::Facts(waiting),
            },
        ],
        presets: Vec::new(),
    }])
    .unwrap();
    let on = |rule: &str| Level {
        rule: RuleId::parse(rule).unwrap(),
        severity: Severity::Error,
        options: Options::new(),
    };
    let rules = registry
        .ruleset(
            &[],
            &[
                on("sample/verified"),
                on("sample/drafted"),
                on("sample/waiting"),
            ],
        )
        .unwrap();
    let drafted = |recorded: Vec<Record>| {
        let mut forge = forge("b");
        forge.recorded = recorded;
        forge.draft = true;
        forge
    };
    let unverified = drafted(Vec::new());
    let refused = mergelint_runtime::ready(
        Dock {
            rules: &rules,
            ..dock(&unverified)
        },
        "7",
    )
    .unwrap();
    assert!(
        matches!(refused, mergelint_runtime::Readying::Refused(_)),
        "{refused:?}"
    );
    assert!(unverified.readied.borrow().is_empty());
    let verified = drafted(verified_at_head());
    let marked = mergelint_runtime::ready(
        Dock {
            rules: &rules,
            ..dock(&verified)
        },
        "7",
    )
    .unwrap();
    assert_eq!(marked, mergelint_runtime::Readying::Marked(sha("b")));
    assert_eq!(
        *verified.readied.borrow(),
        [format!("7 at {}", "b".repeat(40))]
    );
    let ready = forge("b");
    assert_eq!(
        mergelint_runtime::ready(
            Dock {
                rules: &rules,
                ..dock(&ready)
            },
            "7",
        )
        .unwrap(),
        mergelint_runtime::Readying::NotDraft
    );
    assert!(ready.readied.borrow().is_empty());
}

#[test]
fn a_check_reused_by_its_paths_holds_while_they_hold_and_by_the_whole_tree_when_they_cannot_be_listed()
 {
    let desk = desk("b", false);
    let config = parse(
        "[checks.screens]\nrun = \"pnpm screens\"\nwhen = { paths = [\"ui/**\"] }\nreuse = \"paths\"\n",
    )
    .unwrap();
    rehearse(machine(&desk), &config, false).unwrap();
    *desk.tree.borrow_mut() = Some("tree-two".to_owned());
    let elsewhere = rehearse(machine(&desk), &config, false).unwrap();
    assert_eq!(elsewhere.reused_by_paths, ["screens"]);
    assert!(elsewhere.reused.is_empty());
    *desk.under_its_paths.borrow_mut() = Some("ui-two".to_owned());
    assert!(
        rehearse(machine(&desk), &config, false)
            .unwrap()
            .reused_by_paths
            .is_empty()
    );
    assert_eq!(desk.ran.borrow().len(), 2);
    *desk.under_its_paths.borrow_mut() = None;
    *desk.tree.borrow_mut() = Some("tree-three".to_owned());
    rehearse(machine(&desk), &config, false).unwrap();
    let unlisted = rehearse(machine(&desk), &config, false).unwrap();
    assert_eq!(unlisted.reused, ["screens"]);
    assert!(unlisted.reused_by_paths.is_empty());
    assert_eq!(desk.ran.borrow().len(), 3);
}

fn check(
    bench: Bench<'_>,
    reference: &str,
    config: &mergelint_config::Config,
    fresh: bool,
    told: Told<'_>,
) -> Result<mergelint_runtime::Checked, CheckError> {
    match mergelint_runtime::check(bench, reference, config, fresh, told)? {
        Checking::Recorded(checked) => Ok(*checked),
        Checking::NothingToRun(names) => panic!("nothing to run: {names:?}"),
    }
}
