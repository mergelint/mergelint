#![cfg(unix)]

use mergelint_adapter_local::Local;
use mergelint_ports::{Checkout, PassCache, Runner, Unreplayed};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=tester@example.invalid",
        ])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn left_in_scratch(folder: &Path) -> Vec<String> {
    fs::read_dir(folder.join(".git/mergelint/scratch"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

fn repository(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "--quiet"]);
    fs::write(folder.join("tracked.txt"), "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "first"]);
    folder
}

#[test]
fn the_head_is_the_full_hash_of_the_checked_out_commit() {
    let folder = repository("head");
    let expected = git(&folder, &["rev-parse", "HEAD"]);
    assert_eq!(
        Local::new(&folder).head().unwrap().as_str(),
        expected.trim()
    );
}

#[test]
fn a_checkout_is_clean_until_a_file_is_changed_or_added() {
    let folder = repository("clean");
    let local = Local::new(&folder);
    assert!(local.clean().unwrap());
    fs::write(folder.join("untracked.txt"), "new\n").unwrap();
    assert!(!local.clean().unwrap());
    fs::remove_file(folder.join("untracked.txt")).unwrap();
    fs::write(folder.join("tracked.txt"), "two\n").unwrap();
    assert!(!local.clean().unwrap());
}

#[test]
fn a_folder_that_is_not_a_checkout_is_an_error() {
    let folder = PathBuf::from("/");
    let error = Local::new(&folder).head().unwrap_err();
    assert!(
        error.0.starts_with("git rev-parse HEAD failed in /"),
        "{error}"
    );
}

#[test]
fn a_command_runs_in_the_folder_and_its_exit_decides() {
    let folder = repository("runs");
    let local = Local::new(&folder);
    let listed = local.run("ls tracked.txt").unwrap();
    assert!(listed.passed);
    assert_eq!(listed.output, "tracked.txt\n");
    let failed = local.run("echo to-out; echo to-err >&2; exit 3").unwrap();
    assert!(!failed.passed);
    assert_eq!(failed.output, "to-out\nto-err\n");
}

#[test]
fn a_command_that_waits_for_input_gets_none() {
    let folder = repository("input");
    let read = Local::new(&folder)
        .run("read line; echo \"got:$line\"")
        .unwrap();
    assert_eq!(read.output, "got:\n");
}

#[test]
fn the_tree_names_the_files_as_they_are_and_is_the_commits_tree_once_committed() {
    let folder = repository("tree");
    let local = Local::new(&folder);
    let committed = local.tree().unwrap();
    assert_eq!(
        committed,
        git(&folder, &["rev-parse", "HEAD^{tree}"]).trim()
    );
    fs::write(folder.join("tracked.txt"), "two\n").unwrap();
    fs::write(folder.join("untracked.txt"), "new\n").unwrap();
    let working = local.tree().unwrap();
    assert_ne!(working, committed);
    assert_eq!(local.tree().unwrap(), working);
    assert_eq!(git(&folder, &["status", "--porcelain"]).lines().count(), 2);
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "second"]);
    assert_eq!(local.tree().unwrap(), working);
    assert!(local.clean().unwrap());
}

#[test]
fn a_remembered_pass_is_for_one_tree_one_check_and_one_command() {
    let folder = repository("remembers");
    let local = Local::new(&folder);
    let tree = local.tree().unwrap();
    assert!(!local.passed(&tree, "test", "cargo test"));
    local.remember(&tree, "test", "cargo test");
    assert!(Local::new(&folder).passed(&tree, "test", "cargo test"));
    assert!(!local.passed(&tree, "test", "cargo test --all"));
    assert!(!local.passed(&tree, "lint", "cargo test"));
    assert!(!local.passed(&"0".repeat(40), "test", "cargo test"));
    assert!(local.clean().unwrap());
}

#[test]
fn a_name_that_is_not_plain_is_never_remembered() {
    let folder = repository("unsafe-name");
    let local = Local::new(&folder);
    let tree = local.tree().unwrap();
    local.remember(&tree, "../escape", "true");
    assert!(!local.passed(&tree, "../escape", "true"));
    assert!(!folder.join(".git/mergelint/passed/escape").exists());
}

#[test]
fn a_turn_is_held_alone_until_it_is_dropped_and_leaves_the_checkout_clean() {
    let folder = repository("turn");
    let local = Local::new(&folder);
    let tree = local.tree().unwrap();
    let turn = local.turn(&tree, "test");
    let held = folder
        .join(".git/mergelint/passed")
        .join(&tree)
        .join("test.running");
    let probe = fs::File::open(&held).unwrap();
    assert!(matches!(
        probe.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    let other = local.turn(&tree, "lint");
    drop(other);
    assert!(local.clean().unwrap());
    drop(turn);
    assert!(probe.try_lock().is_ok());
    drop(local.turn("not a tree", "test"));
}

#[test]
fn a_change_git_was_told_to_overlook_still_makes_the_checkout_unclean() {
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        let folder = repository(&format!("overlooked{mark}"));
        let local = Local::new(&folder);
        fs::create_dir_all(folder.join("nested")).unwrap();
        fs::write(folder.join("with space.txt"), "one\n").unwrap();
        fs::write(folder.join("nested/run.sh"), "echo\n").unwrap();
        std::os::unix::fs::symlink("tracked.txt", folder.join("link")).unwrap();
        git(&folder, &["add", "."]);
        git(&folder, &["commit", "--quiet", "--message", "second"]);
        let files = ["tracked.txt", "with space.txt", "nested/run.sh", "link"];
        git(&folder, &[&["update-index", mark][..], &files[..]].concat());
        assert!(local.clean().unwrap(), "{mark}: marked and unchanged");
        let within = Local::new(&folder.join("nested"));
        fs::write(folder.join("with space.txt"), "two\n").unwrap();
        assert_eq!(git(&folder, &["status", "--porcelain"]), "", "{mark}");
        assert!(!local.clean().unwrap(), "{mark}: content changed");
        assert!(
            !within.clean().unwrap(),
            "{mark}: seen from a folder inside"
        );
        fs::write(folder.join("with space.txt"), "one\n").unwrap();
        assert!(local.clean().unwrap(), "{mark}: changed back");
        git(&folder, &["config", "core.fileMode", "true"]);
        let script = folder.join("nested/run.sh");
        let mut mode = fs::metadata(&script).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o755);
        fs::set_permissions(&script, mode.clone()).unwrap();
        assert!(!local.clean().unwrap(), "{mark}: mode changed");
        std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o644);
        fs::set_permissions(&script, mode).unwrap();
        assert!(local.clean().unwrap(), "{mark}: mode changed back");
        fs::remove_file(folder.join("link")).unwrap();
        std::os::unix::fs::symlink("nested", folder.join("link")).unwrap();
        assert!(!local.clean().unwrap(), "{mark}: link points elsewhere");
        fs::remove_file(folder.join("link")).unwrap();
        std::os::unix::fs::symlink("tracked.txt", folder.join("link")).unwrap();
        fs::remove_file(folder.join("tracked.txt")).unwrap();
        assert_eq!(
            local.clean().unwrap(),
            mark == "--skip-worktree",
            "{mark}: a file that is not there is a change unless it was said not to be checked out"
        );
        assert_eq!(left_in_scratch(&folder), Vec::<String>::new(), "{mark}");
    }
}

#[test]
fn an_edit_made_in_the_same_moment_and_of_the_same_size_still_changes_the_tree() {
    let folder = repository("same-moment");
    let local = Local::new(&folder);
    let committed = local.tree().unwrap();
    fs::write(folder.join("tracked.txt"), "two\n").unwrap();
    assert_ne!(local.tree().unwrap(), committed);
    assert!(!local.clean().unwrap());
}

#[test]
fn an_overlooked_file_changed_without_a_trace_in_its_size_or_time_is_still_seen() {
    let epoch = std::time::SystemTime::UNIX_EPOCH;
    let long_ago = epoch + std::time::Duration::from_secs(1_000_000);
    for (mark, written, trusts) in [
        ("--assume-unchanged", long_ago, "true"),
        ("--skip-worktree", long_ago, "true"),
        ("--assume-unchanged", epoch, "false"),
        ("--skip-worktree", epoch, "false"),
    ] {
        let folder = repository(&format!("traceless{mark}{trusts}"));
        let local = Local::new(&folder);
        let file = folder.join("tracked.txt");
        let dated = || {
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_modified(written)
                .unwrap();
        };
        git(&folder, &["config", "core.trustctime", trusts]);
        dated();
        git(&folder, &["update-index", "--refresh"]);
        git(&folder, &["update-index", mark, "tracked.txt"]);
        let committed = local.tree().unwrap();
        assert!(local.clean().unwrap(), "{mark}: unchanged");
        fs::write(&file, "two\n").unwrap();
        dated();
        assert!(!local.clean().unwrap(), "{mark}: same size, same time");
        assert_ne!(local.tree().unwrap(), committed, "{mark}: the tree");
    }
}

#[test]
fn a_file_put_where_a_sparse_checkout_leaves_one_out_is_compared_like_any_other() {
    for kind in [
        &["sparse-checkout", "set", "--cone", "in"][..],
        &["sparse-checkout", "set", "--no-cone", "/*", "!/out/"],
    ] {
        let folder = repository(&format!("sparse{}", kind[2]));
        fs::create_dir_all(folder.join("in")).unwrap();
        fs::create_dir_all(folder.join("out")).unwrap();
        fs::write(folder.join("in/kept.txt"), "kept\n").unwrap();
        fs::write(folder.join("out/left.txt"), "left\n").unwrap();
        git(&folder, &["add", "."]);
        git(&folder, &["commit", "--quiet", "--message", "folders"]);
        git(&folder, kind);
        assert!(!folder.join("out").exists(), "{kind:?}");
        let local = Local::new(&folder);
        let committed = git(&folder, &["rev-parse", "HEAD^{tree}"]);
        let committed = committed.trim();
        assert!(local.clean().unwrap(), "{kind:?}: left out");
        assert_eq!(local.tree().unwrap(), committed, "{kind:?}: left out");
        fs::create_dir_all(folder.join("out")).unwrap();
        fs::write(folder.join("out/left.txt"), "left\n").unwrap();
        assert!(local.clean().unwrap(), "{kind:?}: there as committed");
        assert_eq!(
            local.tree().unwrap(),
            committed,
            "{kind:?}: there as committed"
        );
        fs::write(folder.join("out/left.txt"), "here\n").unwrap();
        assert!(!local.clean().unwrap(), "{kind:?}: there and changed");
        assert_ne!(
            local.tree().unwrap(),
            committed,
            "{kind:?}: there and changed"
        );
        fs::remove_file(folder.join("out/left.txt")).unwrap();
        fs::write(folder.join("out/new.txt"), "new\n").unwrap();
        assert!(!local.clean().unwrap(), "{kind:?}: a new file");
        assert_ne!(local.tree().unwrap(), committed, "{kind:?}: a new file");
        fs::remove_dir_all(folder.join("out")).unwrap();
        git(&folder, &["sparse-checkout", "reapply"]);
        assert!(local.clean().unwrap(), "{kind:?}: left out again");
        assert_eq!(local.tree().unwrap(), committed, "{kind:?}: left out again");
    }
}

#[test]
fn a_repository_set_to_assume_every_file_unchanged_is_looked_at_all_the_same() {
    let folder = repository("assumes-all");
    git(&folder, &["config", "core.ignoreStat", "true"]);
    fs::write(folder.join("later.txt"), "one\n").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "--quiet", "--message", "later"]);
    assert!(git(&folder, &["ls-files", "-v"]).contains("h later.txt"));
    let local = Local::new(&folder);
    let committed = local.tree().unwrap();
    assert!(local.clean().unwrap());
    fs::write(folder.join("later.txt"), "two\n").unwrap();
    assert_eq!(git(&folder, &["status", "--porcelain"]), "");
    assert!(!local.clean().unwrap());
    assert_ne!(local.tree().unwrap(), committed);
}

#[test]
fn the_tree_names_an_overlooked_file_as_it_is_too() {
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        let folder = repository(&format!("tree-overlooked{mark}"));
        let local = Local::new(&folder);
        let committed = local.tree().unwrap();
        git(&folder, &["update-index", mark, "tracked.txt"]);
        assert_eq!(local.tree().unwrap(), committed, "{mark}: unchanged");
        fs::write(folder.join("tracked.txt"), "two\n").unwrap();
        let changed = local.tree().unwrap();
        assert_ne!(changed, committed, "{mark}: changed");
        fs::write(folder.join("tracked.txt"), "one\n").unwrap();
        assert_eq!(local.tree().unwrap(), committed, "{mark}: changed back");
        assert_eq!(
            git(&folder, &["ls-files", "-v"]).chars().next(),
            Some(if mark == "--skip-worktree" { 'S' } else { 'h' }),
            "{mark}: the mark is still there"
        );
    }
}

#[test]
fn what_a_run_stopped_midway_left_behind_is_removed_by_the_next_and_a_running_one_is_left_alone() {
    let folder = repository("scratch-left");
    let local = Local::new(&folder);
    let scratch = folder.join(".git/mergelint/scratch");
    let stopped = scratch.join("4242-0");
    fs::create_dir_all(&stopped).unwrap();
    fs::write(stopped.join("held"), "").unwrap();
    fs::write(stopped.join("index"), "half written").unwrap();
    fs::write(stopped.join("index.lock"), "").unwrap();
    let running = scratch.join("4343-0");
    fs::create_dir_all(&running).unwrap();
    let held = fs::File::create(running.join("held")).unwrap();
    held.lock().unwrap();
    local.tree().unwrap();
    assert_eq!(left_in_scratch(&folder), ["4343-0"]);
    drop(held);
    local.tree().unwrap();
    assert_eq!(left_in_scratch(&folder), Vec::<String>::new());
}

#[test]
fn a_change_replayed_on_a_moved_base_gives_exactly_the_tree_of_a_clean_rebase_of_it() {
    let folder = repository("replay");
    let local = Local::new(&folder);
    let commit = |file: &str, text: &str, message: &str| {
        fs::write(folder.join(file), text).unwrap();
        git(&folder, &["add", "--all"]);
        git(&folder, &["commit", "--quiet", "--message", message]);
        local.head().unwrap()
    };
    let nested = "def f(request):\n    if admin:\n        allow(request)\n";
    let base = commit("guard.py", &format!("{nested}    done()\n"), "the base");
    git(&folder, &["checkout", "--quiet", "-b", "work"]);
    let audited = format!("{nested}    audit(request)\n    done()\n");
    let verified = commit("guard.py", &audited, "audit every request");
    git(&folder, &["checkout", "--quiet", "-"]);
    let moved = commit("elsewhere.txt", "upstream\n", "the base moves");
    git(&folder, &["checkout", "--quiet", "work"]);
    git(&folder, &["rebase", "--quiet", moved.as_str()]);
    let head = local.head().unwrap();
    assert_ne!(head, verified);
    let replayed = local.replayed(&base, &verified, &moved).unwrap();
    assert_eq!(replayed, local.tree_at(&head).unwrap());
    assert_eq!(
        local.replayed(&base, &verified, &base).unwrap(),
        local.tree_at(&verified).unwrap()
    );
    let indented = format!("{nested}        audit(request)\n    done()\n");
    let changed = commit("guard.py", &indented, "audit admins only");
    assert_ne!(local.tree_at(&changed).unwrap(), replayed);
    assert_eq!(local.replayed(&base, &verified, &moved).unwrap(), replayed);
    assert_eq!(left_in_scratch(&folder), Vec::<String>::new());
}

#[test]
fn the_tree_of_a_commit_is_its_own_whatever_is_on_disk_or_staged() {
    let folder = repository("tree-at");
    let local = Local::new(&folder);
    let head = local.head().unwrap();
    let committed = git(&folder, &["rev-parse", "HEAD^{tree}"]);
    fs::write(folder.join("tracked.txt"), "changed on disk\n").unwrap();
    fs::write(folder.join("untracked.txt"), "new\n").unwrap();
    git(&folder, &["add", "untracked.txt"]);
    assert_eq!(local.tree_at(&head).unwrap(), committed.trim());
    git(&folder, &["commit", "--quiet", "--message", "another"]);
    let other = git(&folder, &["rev-parse", "HEAD"]);
    git(&folder, &["replace", head.as_str(), other.trim()]);
    assert_eq!(local.tree_at(&head).unwrap(), committed.trim());
    let missing = mergelint_model::Sha::parse(&"0".repeat(40)).unwrap();
    assert!(local.tree_at(&missing).is_err());
}

#[test]
fn a_change_that_does_not_apply_cleanly_or_is_not_here_is_not_replayed() {
    let folder = repository("replay-conflict");
    let local = Local::new(&folder);
    let commit = |text: &str, message: &str| {
        fs::write(folder.join("tracked.txt"), text).unwrap();
        git(&folder, &["add", "--all"]);
        git(&folder, &["commit", "--quiet", "--message", message]);
        local.head().unwrap()
    };
    let base = local.head().unwrap();
    git(&folder, &["checkout", "--quiet", "-b", "work"]);
    let verified = commit("ours\n", "our line");
    git(&folder, &["checkout", "--quiet", "-"]);
    let moved = commit("theirs\n", "their line");
    assert_eq!(
        local.replayed(&base, &verified, &moved),
        Err(Unreplayed::Conflicts)
    );
    let missing = mergelint_model::Sha::parse(&"0".repeat(40)).unwrap();
    assert_eq!(
        local.replayed(&base, &missing, &moved),
        Err(Unreplayed::Missing(missing.clone()))
    );
    assert_eq!(
        local.replayed(&missing, &verified, &moved),
        Err(Unreplayed::Missing(missing.clone()))
    );
}

#[test]
fn a_rebase_that_only_the_repositorys_or_the_users_merge_settings_made_clean_is_not_a_replay() {
    for (name, attribute, setting) in [
        ("replay-union", "tracked.txt merge=union\n", None),
        (
            "replay-ours",
            "tracked.txt merge=ours\n",
            Some(("merge.ours.driver", "true")),
        ),
        ("replay-default", "", Some(("merge.default", "union"))),
    ] {
        let folder = repository(name);
        let local = Local::new(&folder);
        let commit = |text: &str, message: &str| {
            fs::write(folder.join("tracked.txt"), text).unwrap();
            git(&folder, &["add", "--all"]);
            git(&folder, &["commit", "--quiet", "--message", message]);
            local.head().unwrap()
        };
        let base = local.head().unwrap();
        git(&folder, &["checkout", "--quiet", "-b", "work"]);
        let verified = commit("ours\n", "our line");
        git(&folder, &["checkout", "--quiet", "-"]);
        let moved = commit("theirs\n", "their line");
        fs::create_dir_all(folder.join(".git/info")).unwrap();
        fs::write(folder.join(".git/info/attributes"), attribute).unwrap();
        if let Some((key, value)) = setting {
            git(&folder, &["config", key, value]);
        }
        git(&folder, &["checkout", "--quiet", "work"]);
        git(&folder, &["rebase", "--quiet", moved.as_str()]);
        assert_ne!(local.head().unwrap(), verified, "{name}");
        assert_eq!(
            local.replayed(&base, &verified, &moved),
            Err(Unreplayed::Conflicts),
            "{name}"
        );
        assert!(local.clean().unwrap(), "{name}");
        assert_eq!(left_in_scratch(&folder), Vec::<String>::new(), "{name}");
    }
}

#[test]
fn a_replay_that_git_cannot_finish_is_not_taken_for_a_change_that_conflicts() {
    let folder = repository("replay-unreadable");
    let local = Local::new(&folder);
    let commit = |text: &str, message: &str| {
        fs::write(folder.join("tracked.txt"), text).unwrap();
        git(&folder, &["add", "--all"]);
        git(&folder, &["commit", "--quiet", "--message", message]);
        local.head().unwrap()
    };
    let lines = |first: &str, last: &str| format!("{first}\nb\nc\nd\ne\nf\ng\n{last}\n");
    let base = commit(&lines("a", "h"), "eight lines");
    git(&folder, &["checkout", "--quiet", "-b", "work"]);
    let verified = commit(&lines("a", "H"), "the last line");
    git(&folder, &["checkout", "--quiet", "-"]);
    let moved = commit(&lines("A", "h"), "the first line");
    assert!(local.replayed(&base, &verified, &moved).is_ok());
    let blob = git(&folder, &["rev-parse", &format!("{verified}:tracked.txt")]);
    let blob = blob.trim();
    fs::remove_file(
        folder
            .join(".git/objects")
            .join(&blob[..2])
            .join(&blob[2..]),
    )
    .unwrap();
    let unreadable = local.replayed(&base, &verified, &moved);
    assert!(
        matches!(&unreadable, Err(Unreplayed::Failed(why)) if why.starts_with("git could not replay it: ")),
        "{unreadable:?}"
    );
}

#[test]
fn the_paths_touched_are_those_since_the_work_left_the_default_branch_committed_or_not() {
    let origin = repository("touched-origin");
    fs::create_dir_all(origin.join("docs")).unwrap();
    fs::write(origin.join("docs/old.md"), "old\n").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "--quiet", "--message", "docs"]);
    let clone = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("touched-clone");
    let _ = fs::remove_dir_all(&clone);
    git(
        origin.parent().unwrap(),
        &[
            "clone",
            "--quiet",
            origin.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    let local = Local::new(&clone);
    assert_eq!(local.touched().unwrap(), Some(Vec::new()));
    git(&clone, &["mv", "docs/old.md", "docs/new.md"]);
    git(&clone, &["commit", "--quiet", "--message", "move"]);
    fs::write(clone.join("tracked.txt"), "changed\n").unwrap();
    fs::create_dir_all(clone.join("ui")).unwrap();
    fs::write(clone.join("ui/fresh.tsx"), "new\n").unwrap();
    assert_eq!(
        Local::new(&clone.join("docs")).touched().unwrap(),
        Some(vec![
            "docs/new.md".to_owned(),
            "docs/old.md".to_owned(),
            "tracked.txt".to_owned(),
            "ui/fresh.tsx".to_owned(),
        ])
    );
    assert_eq!(Local::new(&origin).touched().unwrap(), None);
}

#[test]
fn the_paths_touched_take_in_every_commit_since_the_default_branch_whatever_git_is_set_to_show() {
    let origin = repository("touched-stale-origin");
    let clone = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("touched-stale-clone");
    let _ = fs::remove_dir_all(&clone);
    git(
        origin.parent().unwrap(),
        &[
            "clone",
            "--quiet",
            origin.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    fs::create_dir_all(clone.join("ui")).unwrap();
    fs::create_dir_all(clone.join("sub")).unwrap();
    fs::write(clone.join("ui/x.tsx"), "main's\n").unwrap();
    fs::write(clone.join("sub/mergelint.toml"), "").unwrap();
    git(&clone, &["add", "."]);
    git(
        &clone,
        &[
            "commit",
            "--quiet",
            "--message",
            "what main did since origin/HEAD was read",
        ],
    );
    git(&clone, &["rm", "--quiet", "ui/x.tsx"]);
    git(
        &clone,
        &["commit", "--quiet", "--message", "the work undoes it"],
    );
    git(&clone, &["config", "diff.relative", "true"]);
    fs::write(clone.join("tracked.txt"), "changed\n").unwrap();
    fs::write(clone.join(".git/info/exclude"), "*.log\n").unwrap();
    fs::write(clone.join("ignored.log"), "noise\n").unwrap();
    assert_eq!(
        Local::new(&clone.join("sub")).touched().unwrap(),
        Some(vec![
            "sub/mergelint.toml".to_owned(),
            "tracked.txt".to_owned(),
            "ui/x.tsx".to_owned(),
        ])
    );
}

#[test]
fn a_merge_and_a_submodule_bump_count_however_git_is_set_to_show_logs_and_diffs() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("touched-merges");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let files = ["-c", "protocol.file.allow=always"];
    git(&root, &["init", "--quiet", "sub"]);
    git(
        &root.join("sub"),
        &["commit", "--quiet", "--allow-empty", "--message", "one"],
    );
    let origin = root.join("origin");
    fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--quiet"]);
    fs::write(origin.join("tracked.txt"), "one\n").unwrap();
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "--quiet", "--message", "first"]);
    git(&root, &["clone", "--quiet", "origin", "clone"]);
    let clone = root.join("clone");
    git(
        &clone,
        &[
            &files[..],
            &["submodule", "--quiet", "add", "../sub", "ui/sub"],
        ]
        .concat(),
    );
    git(&clone, &["commit", "--quiet", "--message", "add sub"]);
    fs::create_dir_all(origin.join("ui")).unwrap();
    fs::write(origin.join("ui/x.tsx"), "main's\n").unwrap();
    git(&origin, &["add", "."]);
    git(
        &origin,
        &["commit", "--quiet", "--message", "main changes ui"],
    );
    git(&clone, &["fetch", "--quiet"]);
    git(
        &clone,
        &[
            "merge",
            "--quiet",
            "--strategy",
            "ours",
            "origin/HEAD",
            "--message",
            "keep ours",
        ],
    );
    git(
        &root.join("sub"),
        &["commit", "--quiet", "--allow-empty", "--message", "two"],
    );
    git(
        &clone.join("ui/sub"),
        &[&files[..], &["pull", "--quiet"]].concat(),
    );
    git(&clone, &["add", "ui/sub"]);
    let key = root.join("signing");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .status()
        .unwrap();
    assert!(made.success());
    git(
        &clone,
        &[
            "-c",
            "gpg.format=ssh",
            "-c",
            &format!("user.signingkey={}", key.display()),
            "commit",
            "--quiet",
            "--gpg-sign",
            "--message",
            "bump sub, signed",
        ],
    );
    let expected = Some(vec![
        ".gitmodules".to_owned(),
        "ui/sub".to_owned(),
        "ui/x.tsx".to_owned(),
    ]);
    assert_eq!(Local::new(&clone).touched().unwrap(), expected);
    for (key, value) in [
        ("log.diffMerges", "off"),
        ("diff.ignoreSubmodules", "all"),
        ("diff.relative", "true"),
        ("log.showSignature", "true"),
        ("submodule.ui/sub.ignore", "all"),
    ] {
        git(&clone, &["config", key, value]);
    }
    assert_eq!(Local::new(&clone).touched().unwrap(), expected);
}

#[test]
fn a_submodule_bumped_and_not_committed_counts_however_git_is_set_to_ignore_it() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("touched-bumped");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let files = ["-c", "protocol.file.allow=always"];
    git(&root, &["init", "--quiet", "sub"]);
    git(
        &root.join("sub"),
        &["commit", "--quiet", "--allow-empty", "--message", "one"],
    );
    git(&root, &["init", "--quiet", "origin"]);
    let origin = root.join("origin");
    git(
        &origin,
        &[
            &files[..],
            &["submodule", "--quiet", "add", "../sub", "ui/sub"],
        ]
        .concat(),
    );
    git(&origin, &["commit", "--quiet", "--message", "add sub"]);
    git(
        &root,
        &[
            &files[..],
            &[
                "clone",
                "--quiet",
                "--recurse-submodules",
                "origin",
                "clone",
            ],
        ]
        .concat(),
    );
    let clone = root.join("clone");
    git(&clone, &["config", "diff.ignoreSubmodules", "all"]);
    git(&clone, &["config", "submodule.ui/sub.ignore", "all"]);
    let local = Local::new(&clone);
    assert_eq!(local.touched().unwrap(), Some(Vec::new()));
    git(
        &root.join("sub"),
        &["commit", "--quiet", "--allow-empty", "--message", "two"],
    );
    git(
        &clone.join("ui/sub"),
        &[&files[..], &["pull", "--quiet", "origin", "HEAD"]].concat(),
    );
    assert_eq!(local.touched().unwrap(), Some(vec!["ui/sub".to_owned()]));
}

#[test]
fn when_git_cannot_list_the_paths_the_work_touches_none_are_given() {
    let origin = repository("touched-broken-origin");
    let clone = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("touched-broken-clone");
    let _ = fs::remove_dir_all(&clone);
    git(
        origin.parent().unwrap(),
        &[
            "clone",
            "--quiet",
            origin.to_str().unwrap(),
            clone.to_str().unwrap(),
        ],
    );
    fs::write(clone.join("work.txt"), "work\n").unwrap();
    git(&clone, &["add", "work.txt"]);
    git(&clone, &["commit", "--quiet", "--message", "work"]);
    fs::write(clone.join("more.txt"), "more\n").unwrap();
    git(&clone, &["add", "more.txt"]);
    git(&clone, &["commit", "--quiet", "--message", "more"]);
    let local = Local::new(&clone);
    assert_eq!(
        local.touched().unwrap(),
        Some(vec!["more.txt".to_owned(), "work.txt".to_owned()])
    );
    let tree = git(&clone, &["rev-parse", "HEAD~1^{tree}"]);
    let tree = tree.trim();
    fs::remove_file(clone.join(".git/objects").join(&tree[..2]).join(&tree[2..])).unwrap();
    assert_eq!(local.touched().unwrap(), None);
}

#[test]
fn a_message_command_gets_the_change_and_the_trailers_as_json_and_what_it_prints_is_the_message() {
    use mergelint_model::{Actor, Change};
    use mergelint_ports::MessageCommand;
    let folder = repository("message-command");
    let change = Change {
        head: mergelint_model::Sha::parse(&"b".repeat(40)).unwrap(),
        author: Actor::Agent("worker".to_owned()),
        title: "fix: stop the flicker".to_owned(),
        body: "It flickered.".to_owned(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    };
    let trailers = vec![format!(
        "Mergelint-Record: mergelint-verdict sha={} verdict=PASS by=verifier",
        "b".repeat(40)
    )];
    let local = Local::new(&folder);
    assert_eq!(
        local
            .message(
                "cat > heard.json; printf 'fix: stop the flicker\\n\\nOne render.\\n'",
                &change.brief(),
                &trailers,
            )
            .unwrap(),
        "fix: stop the flicker\n\nOne render.\n"
    );
    let heard: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder.join("heard.json")).unwrap()).unwrap();
    assert_eq!(heard["trailers"], serde_json::json!(trailers));
    assert_eq!(heard["body"], "It flickered.");
    assert!(heard.get("rule").is_none());
    assert_eq!(
        local
            .message("echo broken >&2; exit 2", &change.brief(), &trailers)
            .unwrap_err(),
        "it exited with 2: broken"
    );
}

#[test]
fn a_rule_command_gets_the_change_as_json_and_its_findings_are_read() {
    use mergelint_model::{Actor, Change, Found, RuleId};
    use mergelint_ports::RuleCommand;
    let folder = repository("rule-command");
    let change = Change {
        head: mergelint_model::Sha::parse(&"b".repeat(40)).unwrap(),
        author: Actor::Agent("worker".to_owned()),
        title: "feat: add search".to_owned(),
        body: "![shot](/Users/me/shot.png)".to_owned(),
        paths: vec!["ui/search.tsx".to_owned()],
        ci: Vec::new(),
        span: None,
        proposed: mergelint_model::Proposed {
            onto: mergelint_model::Sha::parse(&"c".repeat(40)).ok(),
            ..Default::default()
        },
        loosens: Vec::new(),
        records: Vec::new(),
        rejected: Vec::new(),
        lines: None,
    };
    let rule = RuleId::parse("team/no-local-images").unwrap();
    let local = Local::new(&folder);
    let script = "cat > heard.json; printf '%s' '{\"findings\":[{\"message\":\"the description links an image on a disk\",\"action\":\"upload it\"},{\"message\":\"looked\",\"owed_by\":\"nobody\"},{\"message\":\"try it on a phone\",\"owed_by\":\"verifier\",\"action\":\"open it on a phone\"}]}'";
    assert_eq!(
        local.judge(&rule, script, &change.brief()).unwrap(),
        [
            Found::author(
                "the description links an image on a disk".to_owned(),
                "upload it"
            ),
            Found::nobody("looked".to_owned()),
            Found::verifier("try it on a phone".to_owned(), "open it on a phone"),
        ]
    );
    let heard: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder.join("heard.json")).unwrap()).unwrap();
    assert_eq!(heard["rule"], "team/no-local-images");
    assert_eq!(heard["head"], "b".repeat(40));
    assert_eq!(heard["body"], "![shot](/Users/me/shot.png)");
    assert_eq!(heard["paths"][0], "ui/search.tsx");
    assert_eq!(heard["onto"], "c".repeat(40));
    assert_eq!(
        (
            heard["draft"].as_bool(),
            heard["labels"].as_array().map(Vec::len)
        ),
        (Some(false), Some(0))
    );
    let refused = |script: &str| local.judge(&rule, script, &change.brief()).unwrap_err();
    assert_eq!(
        refused("echo broken >&2; exit 2"),
        "it exited with 2: broken"
    );
    assert!(refused("echo nope").starts_with("it printed no JSON: "));
    assert_eq!(refused("echo '{}'"), "its JSON has no list of findings");
    assert_eq!(
        refused("echo '{\"findings\":[{\"message\":\"m\"}]}'"),
        "it gave the finding \"m\" without the action that answers it"
    );
    assert_eq!(
        refused(
            "echo '{\"findings\":[{\"message\":\"m\",\"owed_by\":\"boss\",\"action\":\"a\"}]}'"
        ),
        "it gave a finding owed by \"boss\"; use author, verifier or nobody"
    );
}

#[test]
fn a_rule_command_reads_every_key_of_each_record_as_written() {
    use mergelint_model::{Actor, Change, Record, RuleId};
    use mergelint_ports::RuleCommand;
    let folder = repository("rule-command-records");
    let (head, earlier) = ("b".repeat(40), "a".repeat(40));
    let octo = Actor::Person("octo".to_owned());
    let read = |line: &str| Record::parse(line, "team", &octo).unwrap().unwrap();
    let change = Change {
        head: mergelint_model::Sha::parse(&head).unwrap(),
        author: Actor::Agent("worker".to_owned()),
        title: "feat: add search".to_owned(),
        body: String::new(),
        paths: Vec::new(),
        ci: Vec::new(),
        span: None,
        proposed: Default::default(),
        loosens: Vec::new(),
        records: vec![
            read(&format!(
                "team-checks sha={head} result=pass by=worker replaces={earlier} ms=812"
            )),
            read(&format!(
                "team-verify-start sha={head} by=verifier from=other model=small"
            )),
        ],
        rejected: Vec::new(),
        lines: None,
    };
    let rule = RuleId::parse("team/another-model-verifies").unwrap();
    Local::new(&folder)
        .judge(
            &rule,
            "cat > heard.json; echo '{\"findings\":[]}'",
            &change.brief(),
        )
        .unwrap();
    let heard: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(folder.join("heard.json")).unwrap()).unwrap();
    let checks = &heard["records"][0];
    assert_eq!(
        (&checks["replaces"], &checks["ms"], &checks["account"]),
        (
            &serde_json::json!(earlier),
            &serde_json::json!(812),
            &serde_json::json!("octo")
        )
    );
    let started = &heard["records"][1];
    assert_eq!(started["from"], "other");
    assert_eq!(
        started["fields"],
        serde_json::json!({ "sha": head, "by": "verifier", "from": "other", "model": "small" })
    );
}
