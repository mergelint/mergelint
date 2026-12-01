pub mod github;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::ThreadId;
use std::thread::{self, JoinHandle};
use std::time::Duration;

const NOTHING_MORE_IS_COMING: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub head: String,
    pub body: String,
}

fn answer(mut stream: TcpStream, status: &str, reply: &str) -> io::Result<Heard> {
    stream.set_read_timeout(Some(NOTHING_MORE_IS_COMING))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line.is_empty() {
            break;
        }
        let line = line.to_ascii_lowercase();
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        head.push_str(&line);
    }
    let mut sent = vec![0; length];
    reader.read_exact(&mut sent)?;
    let answer = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
        reply.len()
    );
    stream.write_all(answer.as_bytes())?;
    Ok(Heard {
        head,
        body: String::from_utf8_lossy(&sent).into_owned(),
    })
}

fn wakes_when_nobody_calls(address: SocketAddr, called: Receiver<()>, given_up: Arc<AtomicBool>) {
    loop {
        match called.recv_timeout(NOTHING_MORE_IS_COMING) {
            Ok(()) => {}
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                given_up.store(true, Ordering::SeqCst);
                let _ = TcpStream::connect(address);
                return;
            }
        }
    }
}

pub fn http(replies: Vec<(&'static str, String)>) -> io::Result<(String, JoinHandle<Vec<Heard>>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let (calls, called) = mpsc::channel();
    let given_up = Arc::new(AtomicBool::new(false));
    let giving_up = Arc::clone(&given_up);
    thread::spawn(move || wakes_when_nobody_calls(address, called, giving_up));
    let heard = thread::spawn(move || {
        let mut heard = Vec::new();
        for (status, reply) in replies {
            let Ok((stream, _)) = listener.accept() else {
                break;
            };
            if given_up.load(Ordering::SeqCst) || calls.send(()).is_err() {
                break;
            }
            match answer(stream, status, &reply) {
                Ok(one) => heard.push(one),
                Err(_) => break,
            }
        }
        heard
    });
    Ok((format!("http://{address}"), heard))
}

static CLAIMED: Mutex<BTreeMap<PathBuf, ThreadId>> = Mutex::new(BTreeMap::new());

pub fn fresh_folder(root: &str, name: &str) -> io::Result<PathBuf> {
    let folder = Path::new(root).join(name);
    let mut claimed = CLAIMED.lock().unwrap_or_else(PoisonError::into_inner);
    let mine = thread::current().id();
    if *claimed.entry(folder.clone()).or_insert(mine) != mine {
        return Err(io::Error::other(format!(
            "two tests use the folder {name}; give each test folders of its own, since tests run at once"
        )));
    }
    drop(claimed);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

#[cfg(unix)]
pub fn landed(folder: &Path) -> io::Result<()> {
    let steps: [&[&str]; 5] = [
        &["init", "--quiet", "--initial-branch", "main"],
        &["add", "--all"],
        &["commit", "--quiet", "--message", "first"],
        &["update-ref", "refs/remotes/origin/main", "HEAD"],
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    ];
    for step in steps {
        let status = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=tester@example.invalid",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(step)
            .current_dir(folder)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .stdout(std::process::Stdio::null())
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!("git {} failed", step.join(" "))));
        }
    }
    Ok(())
}

pub fn script(folder: &Path, name: &str, body: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(folder)?;
    let program = folder.join(name);
    placed_by_a_child_so_no_fork_holds_it_open(
        &program,
        "printf '%s\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"",
        format!("#!/bin/sh\n{body}"),
    )?;
    Ok(program)
}

pub fn copied_executable(from: &Path, to: &Path) -> io::Result<()> {
    placed_by_a_child_so_no_fork_holds_it_open(to, "cp \"$2\" \"$1\" && chmod 755 \"$1\"", from)
}

fn placed_by_a_child_so_no_fork_holds_it_open(
    program: &Path,
    writes: &str,
    from: impl AsRef<std::ffi::OsStr>,
) -> io::Result<()> {
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", writes, "sh"])
        .arg(program)
        .arg(from)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{} could not be written",
            program.display()
        )))
    }
}

const HEARD: [&str; 11] = [
    "asked",
    "bodies",
    "posted",
    "posted-to",
    "patched",
    "patched-to",
    "merged",
    "merged-to",
    "moved",
    "moved-to",
    "readied",
];

#[cfg(unix)]
pub fn github_cli(tools: &Path, replies: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(replies)?;
    for heard_before in HEARD {
        let _ = fs::remove_file(replies.join(heard_before));
    }
    let at = replies.display();
    script(
        tools,
        "gh",
        &format!(
            "input=$(/bin/cat)\nprintf '%s\\n' \"$@\" >> '{at}/asked'\nprintf '%s\\n' \"$input\" >> '{at}/bodies'\ncase \"$*\" in\n  *'--method POST'*) printf '%s' \"$input\" > '{at}/posted'; printf '%s\\n' \"$@\" > '{at}/posted-to'; echo '{{\"id\":41}}' ;;\n  *'/git/refs/'*) printf '%s' \"$input\" > '{at}/moved'; printf '%s\\n' \"$@\" > '{at}/moved-to'; /bin/cat '{at}/moved.json' ;;\n  *'--method PUT'*) printf '%s' \"$input\" > '{at}/merged'; printf '%s\\n' \"$@\" > '{at}/merged-to'; /bin/cat '{at}/merge.json' ;;\n  *'--method PATCH'*) printf '%s' \"$input\" > '{at}/patched'; printf '%s\\n' \"$@\" > '{at}/patched-to'; echo '{{\"id\":41}}' ;;\n  'api graphql'*) case \"$input\" in\n    *'viewerPermission'*) if [ -f '{at}/permission.json' ]; then /bin/cat '{at}/permission.json'; else echo '{{\"data\":{{\"repository\":{{\"viewerPermission\":\"WRITE\"}}}}}}'; fi ;;\n    *'markPullRequestReadyForReview'*) printf '%s' \"$input\" > '{at}/readied'; echo '{{\"data\":{{\"markPullRequestReadyForReview\":{{\"pullRequest\":{{\"isDraft\":false}}}}}}}}' ;;\n    *'history(first'*) /bin/cat '{at}/line.json' ;;\n    *'fragment landed'*) /bin/cat '{at}/landed.json' ;;\n    *'fragment before'*) for kept in '{at}'/before-*.json; do [ -f \"$kept\" ] || continue; sha=${{kept##*/before-}}; sha=${{sha%.json}}; case \"$input\" in *\"$sha\"*) /bin/cat \"$kept\"; exit 0 ;; esac; done; /bin/cat '{at}/before.json' ;;\n    *'c0: object'*) /bin/cat '{at}/own.json' ;;\n    *'HEAD:mergelint.toml'*) if [ -f '{at}/rules.json' ]; then /bin/cat '{at}/rules.json'; else echo '{{\"data\":{{\"repository\":{{\"object\":null}}}}}}'; fi ;;\n    *':mergelint.toml'*) if [ -f '{at}/rules-at.json' ]; then /bin/cat '{at}/rules-at.json'; elif [ -f '{at}/rules.json' ]; then /bin/cat '{at}/rules.json'; else echo '{{\"data\":{{\"repository\":{{\"object\":null}}}}}}'; fi ;;\n    *) for kept in '{at}'/commit-*.json; do [ -f \"$kept\" ] || continue; sha=${{kept##*/commit-}}; sha=${{sha%.json}}; case \"$input\" in *\"$sha\"*) /bin/cat \"$kept\"; exit 0 ;; esac; done; if [ -f '{at}/posted' ] && [ -f '{at}/graphql-after.json' ]; then /bin/cat '{at}/graphql-after.json'; else /bin/cat '{at}/graphql.json'; fi ;;\n  esac ;;\n  *'/releases/assets/'*) for last; do :; done; /bin/cat '{at}'/asset-\"${{last##*/}}\" ;;\n  *'/releases/latest'*) /bin/cat '{at}/release.json' ;;\n  *'/compare/'*) for kept in '{at}'/compare-*.json; do [ -f \"$kept\" ] || continue; sha=${{kept##*/compare-}}; sha=${{sha%.json}}; case \"$*\" in *\"...$sha\"*) /bin/cat \"$kept\"; exit 0 ;; esac; done; if [ -f '{at}/compare.json' ]; then /bin/cat '{at}/compare.json'; else /bin/cat '{at}/rest.json'; fi ;;\n  *'/pulls?'*) /bin/cat '{at}/pulls.json' ;;\n  *'/pulls/'[0-9]) /bin/cat '{at}/pull.json' ;;\n  *) /bin/cat '{at}/rest.json' ;;\nesac"
        ),
    )
}
