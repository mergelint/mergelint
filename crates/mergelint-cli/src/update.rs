use mergelint_adapter_github::{Endpoints, Github};
use mergelint_adapter_local::Binary;
use mergelint_runtime::{Updated, update};
use std::fs;

const RELEASES: &str = "mergelint/mergelint";

fn set(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn target() -> Result<&'static str, String> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("aarch64", "macos") => Ok("aarch64-apple-darwin"),
        ("x86_64", "macos") => Ok("x86_64-apple-darwin"),
        ("aarch64", "linux") => Ok("aarch64-unknown-linux-musl"),
        ("x86_64", "linux") => Ok("x86_64-unknown-linux-musl"),
        (arch, os) => Err(format!(
            "no release of mergelint is built for {os} on {arch}; build it with `cargo install --git https://github.com/{RELEASES}`"
        )),
    }
}

pub fn run(install: bool) -> Result<String, String> {
    let repository = set("MERGELINT_RELEASES").unwrap_or_else(|| RELEASES.to_owned());
    let releases = match set("GITHUB_TOKEN").or_else(|| set("GH_TOKEN")) {
        Some(token) => Github::with_token(
            Endpoints::from(
                set("GITHUB_API_URL").as_deref(),
                set("GITHUB_GRAPHQL_URL").as_deref(),
            ),
            &token,
            Some(&repository),
            "mergelint",
            &[],
        ),
        None => Github::with_cli("gh", None, Some(&repository), "mergelint", &[]),
    }
    .map_err(|error| error.to_string())?;
    let running = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|error| {
            format!("where this mergelint is installed could not be found: {error}")
        })?;
    let now = env!("CARGO_PKG_VERSION");
    match update(&releases, &Binary::at(running), now, target()?, install) {
        Ok(Updated::Newest(now)) => Ok(format!("mergelint {now} is the newest release\n")),
        Ok(Updated::Available { now, out }) => Ok(format!(
            "mergelint {out} is out, and this is {now}; `mergelint update` installs it\n"
        )),
        Ok(Updated::Installed { from, to, at }) => Ok(format!(
            "updated mergelint {from} to {to} at {at}\nthe skill for agents changes with it: `mergelint skill` prints the one for {to}\n"
        )),
        Err(error) => Err(error.to_string()),
    }
}
