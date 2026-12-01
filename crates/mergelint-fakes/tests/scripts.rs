#![cfg(unix)]

use mergelint_fakes::{copied_executable, fresh_folder, script};
use std::process::Command;
use std::thread;

#[test]
fn a_script_runs_as_soon_as_it_is_written_while_other_threads_write_and_run_theirs() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "scripts-at-once").unwrap();
    let workers: Vec<_> = (0..8)
        .map(|worker| {
            let folder = root.join(worker.to_string());
            thread::spawn(move || {
                for round in 0..40 {
                    let program = script(&folder, &format!("run-{round}"), "exit 0").unwrap();
                    let copy = folder.join(format!("copy-{round}"));
                    copied_executable(&program, &copy).unwrap();
                    for ran in [&program, &copy] {
                        let status = Command::new(ran).status();
                        assert!(
                            status.as_ref().is_ok_and(|status| status.success()),
                            "{}: {status:?}",
                            ran.display()
                        );
                    }
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
}
