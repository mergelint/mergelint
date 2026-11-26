use mergelint_config::parse;
use mergelint_model::{Actor, Change, Sha, Verdict};
use mergelint_ports::{
    ChangeSource, Checkout, LocalError, PassCache, Ran, RecordWriter, Runner, SourceError,
};
use mergelint_runtime::{Bench, CheckError, Machine, check, rehearse, submit, verdict};
use std::cell::RefCell;
use std::collections::BTreeSet;

fn sha(letter: &str) -> Sha {
    Sha::parse(&letter.repeat(40)).unwrap()
}

#[derive(Debug)]
struct Forge {
    head: Sha,
    written: RefCell<Vec<String>>,
}

impl ChangeSource for Forge {
    fn change(&self, _: &str) -> Result<Change, SourceError> {
        Ok(Change {
            head: self.head.clone(),
            author: Actor::Agent("worker".to_owned()),
            title: String::new(),
            body: String::new(),
            paths: Vec::new(),
            ci: Vec::new(),
            records: Vec::new(),
            rejected: Vec::new(),
        })
    }
}

impl RecordWriter for Forge {
    fn write(&self, reference: &str, comment: &str) -> Result<(), SourceError> {
        self.written
            .borrow_mut()
            .push(format!("{reference}: {comment}"));
        Ok(())
    }
}

#[derive(Debug)]
struct Desk {
    head: Sha,
    clean: bool,
    tree: RefCell<Option<String>>,
    ran: RefCell<Vec<String>>,
    remembered: RefCell<BTreeSet<(String, String, String)>>,
}

impl Checkout for Desk {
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
}

impl Runner for Desk {
    fn run(&self, command: &str) -> Result<Ran, LocalError> {
        self.ran.borrow_mut().push(command.to_owned());
        Ok(Ran {
            passed: !command.contains("broken"),
            output: format!("output of {command}\n"),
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
}

fn forge(head: &str) -> Forge {
    Forge {
        head: sha(head),
        written: RefCell::new(Vec::new()),
    }
}

fn desk(head: &str, clean: bool) -> Desk {
    Desk {
        head: sha(head),
        clean,
        tree: RefCell::new(Some("tree-one".to_owned())),
        ran: RefCell::new(Vec::new()),
        remembered: RefCell::new(BTreeSet::new()),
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
    }
}

const PASSING: &str = "[checks.lint]\nrun = \"lint .\"\n\n[checks.test]\nrun = \"test all\"\n";
const FAILING: &str = "[checks.lint]\nrun = \"broken lint\"\n\n[checks.test]\nrun = \"test all\"\n\n[checks.types]\nrun = \"broken types\"\n";

#[test]
fn every_declared_check_runs_and_a_pass_is_recorded_at_the_head() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let checked = check(
        bench(&forge, &desk),
        "7",
        &parse(PASSING).unwrap(),
        false,
        None,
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
            "7: <!--\nmergelint-checks sha={head} result=pass\n-->\n### ✅ Checks passed\n\nThe checks this repository declares in `mergelint.toml` were run on commit `bbbbbbbbbbbb`, and all of them passed.\n\n| Check | Command | Result |\n| --- | --- | --- |\n| `lint` | `lint .` | ✅ passed |\n| `test` | `test all` | ✅ passed |\n"
        )),
        "{}",
        written[0]
    );
    assert!(written[0].contains(&format!("it counts for commit {head} only")));
}

#[test]
fn a_failing_check_does_not_stop_the_others_and_a_fail_is_recorded_with_their_names() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let checked = check(
        bench(&forge, &desk),
        "7",
        &parse(FAILING).unwrap(),
        false,
        None,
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
            "7: <!--\nmergelint-checks sha={} result=fail\n-->\n### ❌ Checks failed\n\nThe checks this repository declares in `mergelint.toml` were run on commit `bbbbbbbbbbbb`, and 2 of 3 failed.\n",
            "b".repeat(40)
        )),
        "{}",
        written[0]
    );
    assert!(written[0].contains(
        "| `lint` | `broken lint` | ❌ failed |\n| `test` | `test all` | ✅ passed |\n| `types` | `broken types` | ❌ failed |\n"
    ));
    assert!(written[0].contains("The output is not posted here"));
    assert!(!written[0].contains("output of broken lint"));
}

#[test]
fn the_configured_prefix_starts_the_record() {
    let (forge, desk) = (forge("b"), desk("b", true));
    let config = parse(&format!("{PASSING}\n[records]\nprefix = \"acme\"\n")).unwrap();
    check(bench(&forge, &desk), "7", &config, false, None).unwrap();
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
            None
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
            None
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
        check(bench(&forge, &desk), "7", &parse("").unwrap(), false, None).unwrap_err(),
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
    let checked = check(bench(&forge, &desk), "7", &config, false, None).unwrap();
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
        &config,
    );
    assert_eq!(at.unwrap(), sha("b"));
    verdict(bench(&forge, &desk), "7", Verdict::Fail, None, &config).unwrap();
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
        verdict(bench(&moved, &behind), "7", Verdict::Pass, None, &config).unwrap_err(),
        CheckError::NotAtHead { .. }
    ));
    let (forge, dirty) = (forge("b"), desk("b", false));
    assert_eq!(
        verdict(bench(&forge, &dirty), "7", Verdict::Pass, None, &config).unwrap_err(),
        CheckError::Dirty(sha("b"))
    );
    assert!(moved.written.borrow().is_empty() && forge.written.borrow().is_empty());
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
            &config
        )
        .unwrap_err(),
        CheckError::InvalidName("a b".to_owned())
    );
    assert_eq!(
        submit(&forge, &forge, "7", "x verdict=PASS", &config).unwrap_err(),
        CheckError::InvalidName("x verdict=PASS".to_owned())
    );
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_submit_names_the_author_at_the_pull_requests_head() {
    let forge = forge("b");
    let at = submit(&forge, &forge, "7", "worker", &parse("").unwrap()).unwrap();
    assert_eq!(at, sha("b"));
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
    check(bench(&forge, &desk), "7", &config, false, Some("worker")).unwrap();
    let head = "b".repeat(40);
    let written = forge.written.borrow();
    assert!(
        written[0].starts_with(&format!(
            "7: <!--\nmergelint-submit sha={head} by=worker\nmergelint-checks sha={head} result=pass\n-->\n### ✅ Checks passed\n"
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
        check(bench(&forge, &desk), "7", &config, false, Some("two words")).unwrap_err(),
        CheckError::InvalidName("two words".to_owned())
    );
}
