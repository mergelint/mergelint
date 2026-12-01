<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/mergelint-logo-dark.svg">
    <img alt="mergelint" src="docs/assets/mergelint-logo-light.svg" width="360">
  </picture>
</h1>

<p align="center"><strong>A linter for changes: safely auto-merge your agents' work, only when it was checked and independently verified.</strong></p>

A code linter judges the code at one commit. mergelint judges the change: how
it was verified before it reaches `main` (which checks ran on which commit, who
gave the verdict, whether that verdict still covers the head) and whether it
loosens the rules it is judged by. The code itself is left to the checks a
repository runs and to whoever verifies the change.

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
  that loosens `mergelint.toml` is left to a person, or lands once one of the
  people the rules name approves it on the forge.
- `audit` and `stats` look back at what reached the default branch: what the
  rules would have caught, how verification went, what each check costs and
  catches, and, split at a commit or against a `[budget]`, whether a change to
  the process helped.
- `doctor` says what is set up, `update` installs the newest release, and
  `skill` prints what an agent is told, for the version installed.

[docs/commands.md](docs/commands.md) says what is built and what is planned.

## Install

```sh
curl -fsSL https://github.com/mergelint/mergelint/releases/latest/download/install.sh | sh
```

The script downloads the binary built for this machine (macOS or Linux, Apple
silicon, ARM or x86-64), checks its SHA-256 against the release's
`SHA256SUMS`, and puts it in `~/.local/bin`, or in `MERGELINT_INSTALL_DIR`.
`MERGELINT_VERSION=v0.2.0` installs that release instead of the newest. Where
`curl` cannot download, it tries the GitHub CLI.

After that, `mergelint update` installs each newer release in place, and
`mergelint doctor` says what is set up and what to fix.

## Connect

### GitHub

mergelint reads each change, and writes its records as comments, on GitHub.
It calls GitHub's API with the token in `GITHUB_TOKEN` or `GH_TOKEN` when one
is set, and otherwise goes through the GitHub CLI, signed in with
`gh auth login`. The repository is the one `GITHUB_REPOSITORY` names as
`owner/name`, or else the one the `origin` remote points at. For a repository
on GitHub Enterprise Server, the token is used once `GITHUB_API_URL` names
the server's API, and `GITHUB_GRAPHQL_URL` its GraphQL address where that is
not the usual one; until then mergelint goes through the GitHub CLI signed in
to that host. `GITHUB_SERVER_URL` names the host a `GITHUB_REPOSITORY` is on.

In GitHub Actions, mergelint needs nothing installed besides itself; give it
the job's token as `GITHUB_TOKEN` in the step's `env`. Judging only reads:
this repository's [mergelint.yml](.github/workflows/mergelint.yml) judges
each pull request with `can-merge` and `next`, with `contents`,
`pull-requests`, `issues`, `checks` and `statuses` at `read`. Recording checks
and verdicts, and landing, write comments and merge, so they need a token that
may write to the repository.

Another forge is reached through a command a repository names; see
[docs/forge-command.md](docs/forge-command.md).

### Jev, for rules that ask

Most rules are decided from facts. A rule that asks a question, such as
`pstack/description-says-why`, which asks whether the description gives a
reason the change is needed beyond what was changed, is answered by
[TypeSafe's Jev](https://docs.typesafe.ai), a small model that returns the
probability of yes, which the rule judges by fixed thresholds. Name it in
`mergelint.toml`:

```toml
[oracle]
use = "jev"
```

and put the key in the environment as `TYPESAFE_API_KEY`; `mergelint.toml`
has no place for it. Then the title and description such a rule asks about
are sent to TypeSafe. Without the key nothing is sent, and the rule warns and
stops nothing, as it does when Jev cannot be reached or is unsure. A rule that
asks is off until a repository turns it on, and `mergelint rules` marks the
rules that ask.

## Use

In a repository, write a first `mergelint.toml` with the commands it is
tested with, and land it:

```sh
mergelint init --check test="cargo test"
```

Then each change, a pull request or a commit, goes the same way. The author
records the checks, a verifier that did not write it records a verdict at the
depth its paths ask for, and the change lands only when the rules say it can:

```sh
mergelint check <change> --by <author>
mergelint verify-start <change> --by <verifier>
mergelint verdict <change> PASS --by <verifier> --head <commit>
mergelint land <change> --by <author>
```

`mergelint next <change>` says at any point whose move it is and what to do,
and `mergelint can-merge <change>` what still stops it. Agents are told the
same through the skill below.

## For agents

The skill that teaches an agent the commands applies only in a repository
that has a `mergelint.toml`; elsewhere an agent leaves mergelint alone unless
asked to set it up. Install it with [skills](https://skills.sh), which keeps
it with the agent's other skills:

```sh
npx skills add mergelint/mergelint
```

In Claude Code, as a plugin:

```text
/plugin install mergelint --marketplace mergelint/mergelint
```

`plugin.json` at the root makes the repository a Codex plugin with the same
skill.

What these install is short: when mergelint applies, how to install it, and
to run `mergelint skill`, which prints the rest for the version installed. So
the skill never describes a command the binary does not have, even when the
repository is ahead of the last release, and `mergelint update` brings the
rest up to date with the binary. To install all of it as a file instead, put
it where your agent reads skills:

```sh
mergelint skill > ~/.claude/skills/mergelint/SKILL.md
```

That copy names the version it is for, and tells an agent whose
`mergelint --version` says another to read `mergelint skill` instead.

## Read

- [docs/concept.md](docs/concept.md): what mergelint is for, and what it leaves alone
- [docs/architecture.md](docs/architecture.md): the crates, what may depend on what, how plugins and adapters fit
- [docs/record-format.md](docs/record-format.md): the lines that record a check or a verdict
- [docs/commands.md](docs/commands.md): the commands
- [docs/forge-command.md](docs/forge-command.md): supporting a forge other than GitHub with a command of your own
- [docs/rule-command.md](docs/rule-command.md): a rule of your own as a command, in any language
- [docs/releasing.md](docs/releasing.md): how a release is cut and what it holds
- [docs/open-questions.md](docs/open-questions.md): what is not decided yet
- [SECURITY.md](SECURITY.md): reporting a vulnerability, and what mergelint runs and reads
- [skills/mergelint.md](skills/mergelint.md): what an agent is told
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
