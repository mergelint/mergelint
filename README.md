# mergelint

**A linter for changes: safely auto-merge your agents' work, only when it was checked and independently verified.**

A code linter reads the code. mergelint reads how a change was verified before
it reaches `main`: which checks ran on which commit, who gave the verdict, and
whether that verdict still covers the head.

Agents do the work. mergelint holds the process: the rules are in one file, they
are judged by a program, and the same facts always give the same answer.

```toml
extends = ["mergelint/recommended", "pstack/recommended"]

[rules]
"pstack/pr-body-format" = ["error", { max_lines = 60 }]
"pstack/description-says-why" = "warn"

[checks.test]
run = "pnpm vitest run"
```

Rules come from plugins. `pstack/recommended` brings the conventions of
[pstack](https://github.com/cursor/plugins/tree/main/pstack); a repository
loosens, tightens or turns off each rule in its own `mergelint.toml`, and adds
rules of its own there without writing code:

```toml
[rule."team/migration-needs-plan"]
summary = "A migration comes with a plan."
when    = { paths = ["db/migrations/**"] }
require = { heading = "Migration plan" }
```

It also says how deep each kind of change is to be verified, so a change to the
docs is not verified like a change to the code:

```toml
[[verify]]
name = "light"
only = ["docs/**", "**/*.md"]
ask  = "Read the diff without running anything: is each changed sentence true of the code, and does each changed test check what its name says?"

[[verify]]
name = "full"
ask  = "Read the diff against what the messages claim, then try for real, in a checkout of the head, the three things most likely to be wrong."
```

## Status

Early. `mergelint check <pull request>` runs the checks a repository declares
and records the result on the pull request. `mergelint can-merge <pull request>`
reads the pull request, its records and its CI results, and judges it by the
rules in the default branch's `mergelint.toml`. `mergelint verdict` records a verifier's verdict,
`mergelint next` says whose move it is, `mergelint land` merges a change only
when it can merge, and `mergelint audit` shows what the rules would have
caught in what is already merged. A change is a pull request
or, without one, a commit. They reach GitHub with a token or through the GitHub
CLI, and any other forge through a command a repository names. Releases are
built for macOS and Linux; see Install. [docs/commands.md](docs/commands.md) says what is built and what is
planned.

## Install

```sh
gh release download --repo mergelint/mergelint --pattern install.sh --output - | sh
```

The script downloads the binary built for this machine (macOS or Linux, Apple
silicon, ARM or x86-64), checks its SHA-256 against the release's
`SHA256SUMS`, and puts it in `~/.local/bin`, or in `MERGELINT_INSTALL_DIR`.
`MERGELINT_VERSION=v0.1.0` installs that release instead of the newest. The
GitHub CLI reaches the repository while it is private, logged in or with
`GH_TOKEN` set; once it is public, `curl` does too:

```sh
curl -fsSL https://github.com/mergelint/mergelint/releases/latest/download/install.sh | sh
```

After that, `mergelint update` installs each newer release in place, and
`mergelint doctor` says what is set up and what to fix.

## For agents

The skill that teaches an agent the commands is in `skills/mergelint`.

```sh
npx skills add mergelint/mergelint
```

In Claude Code, as a plugin:

```text
/plugin install mergelint --marketplace mergelint/mergelint
```

`plugin.json` at the root makes the repository a Codex plugin with the same
skill.

## Read

- [docs/concept.md](docs/concept.md): what mergelint is for, and what it leaves alone
- [docs/architecture.md](docs/architecture.md): the crates, what may depend on what, how plugins and adapters fit
- [docs/record-format.md](docs/record-format.md): the lines that record a check or a verdict
- [docs/commands.md](docs/commands.md): the commands
- [docs/forge-command.md](docs/forge-command.md): supporting a forge other than GitHub with a command of your own
- [docs/rule-command.md](docs/rule-command.md): a rule of your own as a command, in any language
- [docs/releasing.md](docs/releasing.md): how a release is cut and what it holds
- [AGENTS.md](AGENTS.md): how to work in this repository

## Build

```sh
cargo xtask check
cargo run -p mergelint-cli -- rules
cargo run -p mergelint-cli -- check <pull request>
cargo run -p mergelint-cli -- can-merge <pull request>
```

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in this work
by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
