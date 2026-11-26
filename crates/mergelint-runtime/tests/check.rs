use mergelint_config::parse;
use mergelint_model::{Actor, Change, Sha};
use mergelint_ports::{ChangeSource, Checkout, LocalError, Ran, RecordWriter, Runner, SourceError};
use mergelint_runtime::{Bench, CheckError, check, rehearse};
use std::cell::RefCell;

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
struct Machine {
    head: Sha,
    clean: bool,
    ran: RefCell<Vec<String>>,
}

impl Checkout for Machine {
    fn head(&self) -> Result<Sha, LocalError> {
        Ok(self.head.clone())
    }

    fn clean(&self) -> Result<bool, LocalError> {
        Ok(self.clean)
    }
}

impl Runner for Machine {
    fn run(&self, command: &str) -> Result<Ran, LocalError> {
        self.ran.borrow_mut().push(command.to_owned());
        Ok(Ran {
            passed: !command.contains("broken"),
            output: format!("output of {command}\n"),
        })
    }
}

fn forge(head: &str) -> Forge {
    Forge {
        head: sha(head),
        written: RefCell::new(Vec::new()),
    }
}

fn machine(head: &str, clean: bool) -> Machine {
    Machine {
        head: sha(head),
        clean,
        ran: RefCell::new(Vec::new()),
    }
}

fn bench<'a>(forge: &'a Forge, machine: &'a Machine) -> Bench<'a> {
    Bench {
        changes: forge,
        records: forge,
        checkout: machine,
        runner: machine,
    }
}

const PASSING: &str = "[checks.lint]\nrun = \"lint .\"\n\n[checks.test]\nrun = \"test all\"\n";
const FAILING: &str = "[checks.lint]\nrun = \"broken lint\"\n\n[checks.test]\nrun = \"test all\"\n\n[checks.types]\nrun = \"broken types\"\n";

#[test]
fn every_declared_check_runs_and_a_pass_is_recorded_at_the_head() {
    let (forge, machine) = (forge("b"), machine("b", true));
    let checked = check(bench(&forge, &machine), "7", &parse(PASSING).unwrap()).unwrap();
    assert!(checked.failed.is_empty());
    assert_eq!(checked.head, sha("b"));
    assert_eq!(*machine.ran.borrow(), ["lint .", "test all"]);
    assert_eq!(
        *forge.written.borrow(),
        [format!(
            "7: mergelint-checks sha={} result=pass",
            "b".repeat(40)
        )]
    );
}

#[test]
fn a_failing_check_does_not_stop_the_others_and_a_fail_is_recorded_with_their_names() {
    let (forge, machine) = (forge("b"), machine("b", true));
    let checked = check(bench(&forge, &machine), "7", &parse(FAILING).unwrap()).unwrap();
    assert_eq!(machine.ran.borrow().len(), 3);
    let failed: Vec<(&str, &str)> = checked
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
    assert_eq!(
        *forge.written.borrow(),
        [format!(
            "7: mergelint-checks sha={} result=fail\n\nFailed: lint, types",
            "b".repeat(40)
        )]
    );
}

#[test]
fn the_configured_prefix_starts_the_record() {
    let (forge, machine) = (forge("b"), machine("b", true));
    let config = parse(&format!("{PASSING}\n[records]\nprefix = \"acme\"\n")).unwrap();
    check(bench(&forge, &machine), "7", &config).unwrap();
    assert!(forge.written.borrow()[0].starts_with("7: acme-checks sha="));
}

#[test]
fn nothing_runs_or_is_recorded_on_a_checkout_with_changes_outside_its_commit() {
    let (forge, machine) = (forge("b"), machine("b", false));
    assert_eq!(
        check(bench(&forge, &machine), "7", &parse(PASSING).unwrap()).unwrap_err(),
        CheckError::Dirty(sha("b"))
    );
    assert!(machine.ran.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn nothing_runs_or_is_recorded_on_a_checkout_that_is_not_the_pull_requests_head() {
    let (forge, machine) = (forge("b"), machine("a", true));
    assert_eq!(
        check(bench(&forge, &machine), "7", &parse(PASSING).unwrap()).unwrap_err(),
        CheckError::NotAtHead {
            head: sha("b"),
            checkout: sha("a")
        }
    );
    assert!(machine.ran.borrow().is_empty());
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_file_that_declares_no_checks_is_an_error_not_a_pass() {
    let (forge, machine) = (forge("b"), machine("b", true));
    assert_eq!(
        check(bench(&forge, &machine), "7", &parse("").unwrap()).unwrap_err(),
        CheckError::NoChecks
    );
    assert!(forge.written.borrow().is_empty());
}

#[test]
fn a_rehearsal_runs_the_checks_on_whatever_is_there_and_records_nothing() {
    let dirty = machine("a", false);
    let failed = rehearse(&dirty, &parse(FAILING).unwrap()).unwrap();
    let names: Vec<&str> = failed.iter().map(|check| check.name.as_str()).collect();
    assert_eq!(names, ["lint", "types"]);
    assert_eq!(dirty.ran.borrow().len(), 3);
    assert!(
        rehearse(&dirty, &parse(PASSING).unwrap())
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        rehearse(&dirty, &parse("").unwrap()).unwrap_err(),
        CheckError::NoChecks
    );
}
