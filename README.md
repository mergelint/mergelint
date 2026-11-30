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

Released for macOS and Linux; see Install. A change is a pull request or,
without one, a commit, on GitHub through a token or the GitHub CLI, or on any
other forge through a command a repository names.

- `check` runs the checks a repository declares, remembers what passed, and
  records each result and how long it took on the change.
- `can-merge` and `next` judge a change by the rules on the default branch
  and say whose move it is; `verify-start` and `verdict` record an independent
  verification, at the depth the change's paths ask for.
- `land` merges only a change that can merge, at the commit it judged, and can
  write the records it was judged by into the commit that lands. A change
  that loosens `mergelint.toml` is left to a person.
- `audit` and `stats` look back at what reached the default branch: what the
  rules would have caught, how verification went, what each check costs and
  catches, and, split at a commit or against a `[budget]`, whether a change to
  the process helped.
- `doctor` says what is set up, and `update` installs the newest release.

[docs/commands.md](docs/commands.md) says what is built and what is planned.

## Install

```sh
gh release download --repo mergelint/mergelint --pattern install.sh --output - | sh
```

The script downloads the binary built for this machine (macOS or Linux, Apple
silicon, ARM or x86-64), checks its SHA-256 against the release's
`SHA256SUMS`, and puts it in `~/.local/bin`, or in `MERGELINT_INSTALL_DIR`.
`MERGELINT_VERSION=v0.2.0` installs that release instead of the newest. The
GitHub CLI reaches the repository while it is private, logged in or with
`GH_TOKEN` set; once it is public, `curl` does too:

```sh
curl -fsSL https://github.com/mergelint/mergelint/releases/latest/download/install.sh | sh
```

After that, `mergelint update` installs each newer release in place, and
`mergelint doctor` says what is set up and what to fix.

## For agents

The skill that teaches an agent the commands is `skills/mergelint/SKILL.md`.
It applies only in a repository that has a `mergelint.toml`; elsewhere an
agent leaves mergelint alone unless asked to set it up. Install it with
[skills](https://skills.sh), which keeps it with the agent's other skills:

```sh
npx skills add mergelint/mergelint
```

In Claude Code, as a plugin:

```text
/plugin install mergelint --marketplace mergelint/mergelint
```

`plugin.json` at the root makes the repository a Codex plugin with the same
skill. Each of these reads the repository, so while it is private they need
to be able to read it, through `gh` or git's own credentials.

The binary carries the same skill for its own version, which needs nothing
else to reach:

```sh
mergelint skill > ~/.claude/skills/mergelint/SKILL.md
```

Put it where your agent reads skills. The skill names the version it is for,
and tells an agent whose `mergelint --version` says another to read
`mergelint skill` instead, so a skill installed from the repository and an
older or newer binary do not disagree for long. After `mergelint update`,
update the skill the way it was installed.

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
