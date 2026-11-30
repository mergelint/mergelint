#![cfg(unix)]

use mergelint_fakes::github::{
    Commit, Pull, comment, commit_files, compared, compared_through, landed, line, own,
};
use mergelint_fakes::{fresh_folder, github_cli};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CARRYING: &str = "extends = [\"mergelint/recommended\"]\n\n[checks.files]\nrun = \"ls guard.py\"\n\n[records]\ncarry = \"same-patch\"\n";
const NOT_CARRYING: &str =
    "extends = [\"mergelint/recommended\"]\n\n[checks.files]\nrun = \"ls guard.py\"\n";

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=t@example.invalid",
        ])
        .args(["-c", "commit.gpgsign=false"])
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{arguments:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct Rebased {
    root: PathBuf,
    folder: PathBuf,
    tools: PathBuf,
    base_then: String,
    verified: String,
    moved: String,
    head: String,
}

fn rebased(name: &str, config: &str) -> Rebased {
    caught_up(name, config, &["rebase", "--quiet"])
}

fn caught_up(name: &str, config: &str, how: &[&str]) -> Rebased {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), name).unwrap();
    let folder = root.join("repository");
    let tools = root.join("tools");
    fs::create_dir_all(&folder).unwrap();
    github_cli(&tools, &root).unwrap();
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]);
    let commit = |file: &str, text: &str, message: &str| {
        fs::write(folder.join(file), text).unwrap();
        git(&folder, &["add", "--all"]);
        git(&folder, &["commit", "--quiet", "--message", message]);
        git(&folder, &["rev-parse", "HEAD"])
    };
    fs::write(folder.join("mergelint.toml"), config).unwrap();
    let base_then = commit("guard.py", "def f():\n    done()\n", "the base");
    git(&folder, &["checkout", "--quiet", "-b", "work"]);
    let verified = commit(
        "guard.py",
        "def f():\n    audit()\n    done()\n",
        "audit every call",
    );
    git(&folder, &["checkout", "--quiet", "main"]);
    let moved = commit("elsewhere.txt", "upstream\n", "the base moves");
    git(&folder, &["checkout", "--quiet", "work"]);
    let mut catching_up = how.to_vec();
    catching_up.push(&moved);
    git(&folder, &catching_up);
    let head = git(&folder, &["rev-parse", "HEAD"]);
    Rebased {
        root,
        folder,
        tools,
        base_then,
        verified,
        moved,
        head,
    }
}

fn verdict(at: &str, base: &str) -> String {
    format!(
        "<!--\nmergelint-verdict sha={at} verdict=PASS by=verifier since={base}\n-->\n### Verdict"
    )
}

fn checks(at: &str, base: &str, replaces: &str) -> String {
    format!(
        "<!--\nmergelint-checks sha={at} result=pass since={base} replaces={replaces}\n-->\n### Checks"
    )
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

impl Rebased {
    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mergelint"))
            .args(arguments)
            .current_dir(&self.folder)
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.tools.display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("GITHUB_REPOSITORY", "acme/widgets")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .output()
            .unwrap()
    }

    fn reply(&self, file: &str, body: String) {
        fs::write(self.root.join(file), body).unwrap();
    }

    fn verified_on_its_own_commit(&self) {
        let mut then = Commit::at(&self.verified);
        then.parent = Some(self.base_then.clone());
        then.comments = vec![comment(
            "hubot",
            "MEMBER",
            &verdict(&self.verified, &self.base_then),
            "01",
        )];
        self.reply(&format!("commit-{}.json", self.verified), then.reply());
        self.reply(
            &format!("compare-{}.json", self.verified),
            compared(1, &self.base_then, &["guard.py"]),
        );
        self.reply("rest.json", commit_files(&["guard.py"]));
        self.reply("compare.json", compared(1, &self.moved, &["guard.py"]));
    }

    fn head_with(&self, comments: Vec<Value>) -> String {
        let mut now = Commit::at(&self.head);
        now.parent = Some(self.moved.clone());
        now.comments = comments;
        now.reply()
    }

    fn posted(&self) -> String {
        let posted = fs::read_to_string(self.root.join("posted")).unwrap();
        let body: Value = serde_json::from_str(&posted).unwrap();
        body["body"].as_str().unwrap().to_owned()
    }
}

#[test]
fn a_commit_rebased_without_a_pull_request_carries_its_verdict_when_told_what_it_replaces() {
    let rebased = rebased("carry-commit", CARRYING);
    rebased.verified_on_its_own_commit();
    let replacing = checks(&rebased.head, &rebased.moved, &rebased.verified);
    rebased.reply("graphql.json", rebased.head_with(Vec::new()));
    rebased.reply(
        "graphql-after.json",
        rebased.head_with(vec![comment("octo", "OWNER", &replacing, "10")]),
    );
    let output = rebased.run(&[
        "check",
        &rebased.head,
        "--by",
        "worker",
        "--replaces",
        &rebased.verified,
    ]);
    assert_eq!(text(output.stderr), "");
    let said = text(output.stdout);
    assert!(
        said.contains(&format!(
            "the same change as {}, replayed on a new base; recorded as replacing it\n",
            rebased.verified
        )),
        "{said}"
    );
    assert!(said.contains("now: it can merge."), "{said}");
    assert!(
        rebased.posted().contains(&format!(
            "mergelint-checks sha={} result=pass since={} replaces={} ms=",
            rebased.head, rebased.moved, rebased.verified
        )),
        "{}",
        rebased.posted()
    );
    rebased.reply(
        "graphql.json",
        rebased.head_with(vec![comment("octo", "OWNER", &replacing, "10")]),
    );
    let judged = rebased.run(&["can-merge", &rebased.head]);
    assert_eq!(text(judged.stdout), "can merge\n");
    fs::write(rebased.folder.join("mergelint.toml"), NOT_CARRYING).unwrap();
    git(
        &rebased.folder,
        &["update-index", "--assume-unchanged", "mergelint.toml"],
    );
    let uncarried = rebased.run(&["can-merge", &rebased.head]);
    assert_eq!(
        text(uncarried.stdout),
        format!(
            "error  mergelint/verdict-covers-head  no verdict was recorded at head {}\ncannot merge\n",
            rebased.head
        )
    );
}

#[test]
fn a_rebase_that_changed_anything_of_the_change_is_not_recorded_as_replacing_it() {
    let rebased = rebased("carry-not-same", CARRYING);
    fs::write(
        rebased.folder.join("guard.py"),
        "def f():\n        audit()\n    done()\n",
    )
    .unwrap();
    git(
        &rebased.folder,
        &["commit", "--quiet", "--all", "--amend", "--no-edit"],
    );
    let head = git(&rebased.folder, &["rev-parse", "HEAD"]);
    let rebased = Rebased { head, ..rebased };
    rebased.verified_on_its_own_commit();
    rebased.reply("graphql.json", rebased.head_with(Vec::new()));
    let output = rebased.run(&["check", &rebased.head, "--replaces", &rebased.verified]);
    let said = text(output.stdout);
    assert!(
        said.contains(&format!(
            "not recorded as replacing {verified}: {verified} replayed on {moved} does not give the files of this head\n",
            verified = rebased.verified,
            moved = rebased.moved
        )),
        "{said}"
    );
    assert!(
        !rebased.posted().contains("replaces="),
        "{}",
        rebased.posted()
    );
}

#[test]
fn a_pull_request_rebased_onto_a_moved_base_finds_the_verdict_it_replaces_by_itself() {
    carries_on_the_pull_request(&rebased("carry-pull", CARRYING));
}

#[test]
fn a_pull_request_that_merged_its_moved_base_in_carries_its_verdict_as_a_rebased_one_does() {
    carries_on_the_pull_request(&caught_up(
        "carry-pull-merged",
        CARRYING,
        &["merge", "--quiet", "--no-edit"],
    ));
}

fn carries_on_the_pull_request(rebased: &Rebased) {
    let mut pull = Pull::at(&rebased.head);
    pull.files = vec!["guard.py".to_owned()];
    pull.comments = vec![comment(
        "hubot",
        "MEMBER",
        &verdict(&rebased.verified, &rebased.base_then),
        "01",
    )];
    rebased.reply("graphql.json", pull.reply());
    let mut after = pull.clone();
    after.comments.push(comment(
        "octo",
        "OWNER",
        &checks(&rebased.head, &rebased.moved, &rebased.verified),
        "10",
    ));
    rebased.reply("graphql-after.json", after.reply());
    rebased.reply("pull.json", "{\"base\":{\"ref\":\"main\"}}".to_owned());
    rebased.reply("compare.json", compared(1, &rebased.moved, &["guard.py"]));
    let output = rebased.run(&["check", "7"]);
    assert_eq!(text(output.stderr), "");
    let said = text(output.stdout);
    assert!(
        said.contains(&format!(
            "the same change as {}, replayed on a new base; recorded as replacing it\n",
            rebased.verified
        )),
        "{said}"
    );
    assert!(
        rebased.posted().contains(&format!(
            "mergelint-checks sha={} result=pass since={} replaces={} ms=",
            rebased.head, rebased.moved, rebased.verified
        )),
        "{}",
        rebased.posted()
    );
    assert!(said.contains("now: it can merge."), "{said}");
    rebased.reply("graphql.json", after.reply());
    assert_eq!(text(rebased.run(&["can-merge", "7"]).stdout), "can merge\n");
    let judged: Value =
        serde_json::from_slice(&rebased.run(&["can-merge", "7", "--json"]).stdout).unwrap();
    assert_eq!(judged["head"], rebased.head.as_str());
    assert_eq!(
        judged["records"]["verdict"]["sha"],
        rebased.verified.as_str()
    );
    assert_eq!(
        judged["records"]["verdict"]["since"],
        rebased.base_then.as_str()
    );
    assert_eq!(
        judged["records"]["replaces"],
        serde_json::json!([rebased.verified])
    );
    assert_eq!(
        judged["records"]["checks"][0]["replaces"],
        rebased.verified.as_str()
    );
}

#[test]
fn audit_takes_a_carried_verdict_for_one_at_the_commit_that_landed() {
    let rebased = rebased("carry-audit", CARRYING);
    rebased.verified_on_its_own_commit();
    rebased.reply(
        "line.json",
        line(&[
            (&rebased.head, Some(&rebased.moved)),
            (&rebased.moved, None),
        ]),
    );
    rebased.reply(
        "landed.json",
        landed(
            "acme/widgets",
            &[(&rebased.head, None), (&rebased.moved, None)],
        ),
    );
    let mut landed_commit = Commit::at(&rebased.head);
    landed_commit.parent = Some(rebased.moved.clone());
    landed_commit.headline = "audit every call".to_owned();
    landed_commit.comments = vec![comment(
        "octo",
        "OWNER",
        &checks(&rebased.head, &rebased.moved, &rebased.verified),
        "10",
    )];
    rebased.reply("own.json", own(&[&landed_commit]));
    let output = rebased.run(&["audit", "--limit", "1"]);
    assert_eq!(text(output.stderr), "");
    let said = text(output.stdout);
    assert_eq!(
        said.lines().next(),
        Some(
            format!(
                "{}  would pass  audit every call (no pull request)",
                &rebased.head[..12]
            )
            .as_str()
        ),
        "{said}"
    );
}

#[test]
fn a_verdict_that_builds_on_an_earlier_one_carries_across_a_rebase_of_both_commits() {
    let root = fresh_folder(env!("CARGO_TARGET_TMPDIR"), "carry-built-on").unwrap();
    let folder = root.join("repository");
    let tools = root.join("tools");
    fs::create_dir_all(&folder).unwrap();
    github_cli(&tools, &root).unwrap();
    git(&folder, &["init", "--quiet", "--initial-branch", "main"]);
    let commit = |file: &str, text: &str, message: &str| {
        fs::write(folder.join(file), text).unwrap();
        git(&folder, &["add", "--all"]);
        git(&folder, &["commit", "--quiet", "--message", message]);
        git(&folder, &["rev-parse", "HEAD"])
    };
    fs::write(
        folder.join("mergelint.toml"),
        format!("{CARRYING}reverify = \"since-last-verdict\"\n"),
    )
    .unwrap();
    let base_then = commit("guard.py", "def f():\n    done()\n", "the base");
    git(&folder, &["checkout", "--quiet", "-b", "work"]);
    let failed = commit("guard.py", "def f():\n    audit()\n", "audit every call");
    let fixed = commit(
        "guard.py",
        "def f():\n    audit()\n    done()\n",
        "keep calling done",
    );
    git(&folder, &["checkout", "--quiet", "main"]);
    let moved = commit("elsewhere.txt", "upstream\n", "the base moves");
    git(&folder, &["checkout", "--quiet", "work"]);
    git(&folder, &["rebase", "--quiet", &moved]);
    let head = git(&folder, &["rev-parse", "HEAD"]);
    let failed_again = git(&folder, &["rev-parse", "HEAD~1"]);
    let reply = |file: &str, body: String| fs::write(root.join(file), body).unwrap();
    let mut first = Commit::at(&failed);
    first.parent = Some(base_then.clone());
    first.comments = vec![comment(
        "hubot",
        "MEMBER",
        &format!("mergelint-verdict sha={failed} verdict=FAIL by=verifier since={base_then}"),
        "01",
    )];
    reply(&format!("before-{failed}.json"), own(&[&first]));
    let mut second = Commit::at(&fixed);
    second.parent = Some(failed.clone());
    second.comments = vec![comment(
        "hubot",
        "MEMBER",
        &format!(
            "mergelint-verdict sha={fixed} verdict=PASS by=verifier since={base_then} after={failed}"
        ),
        "02",
    )];
    reply(&format!("commit-{fixed}.json"), second.reply());
    reply(
        &format!("compare-{fixed}.json"),
        compared_through(&base_then, &[&failed, &fixed], &["guard.py"]),
    );
    let mut first_again = Commit::at(&failed_again);
    first_again.parent = Some(moved.clone());
    reply(&format!("before-{failed_again}.json"), own(&[&first_again]));
    reply(
        "compare.json",
        compared_through(&moved, &[&failed_again, &head], &["guard.py"]),
    );
    let replacing = format!(
        "<!--\nmergelint-checks sha={head} result=pass since={moved} replaces={fixed}\n-->\n### Checks"
    );
    let head_with = |comments: Vec<Value>| {
        let mut now = Commit::at(&head);
        now.parent = Some(failed_again.clone());
        now.comments = comments;
        now.reply()
    };
    reply("graphql.json", head_with(Vec::new()));
    reply(
        "graphql-after.json",
        head_with(vec![comment("octo", "OWNER", &replacing, "10")]),
    );
    let rebased = Rebased {
        root: root.clone(),
        folder: folder.clone(),
        tools,
        base_then,
        verified: fixed.clone(),
        moved,
        head: head.clone(),
    };
    let output = rebased.run(&["check", &head, "--replaces", &fixed]);
    assert_eq!(text(output.stderr), "");
    let said = text(output.stdout);
    assert!(
        said.contains(&format!(
            "the same change as {fixed}, replayed on a new base; recorded as replacing it\n"
        )),
        "{said}"
    );
    assert!(said.contains("now: it can merge."), "{said}");
    reply(
        "graphql.json",
        head_with(vec![comment("octo", "OWNER", &replacing, "10")]),
    );
    assert_eq!(
        text(rebased.run(&["can-merge", &head]).stdout),
        "can merge\n"
    );
}
