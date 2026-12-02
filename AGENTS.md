# mergelint

mergelint is a linter for changes: a command-line tool that judges how a change
was verified before it reaches `main`. Read [docs/concept.md](docs/concept.md)
and [docs/architecture.md](docs/architecture.md) before changing anything. When
this file and a page under `docs/` disagree, the page wins; fix this file.

## Rules

- **English.** Code, commits, pull requests and docs are in English.
- **Small by default.** Build what the current step needs. Delete what stops
  being used. A new crate needs a reason the existing ones cannot serve.
- **Facts and mechanics in the core, opinions in plugins.** If a team could
  reasonably want it otherwise, it is a rule in a plugin, off until a preset or
  a `mergelint.toml` turns it on.
- **Collect, then judge, then report.** Judging is pure: no files, no network,
  no clock, no environment. Whatever a rule needs to know is collected first and
  handed to it as a value.
- **Tests go through the public interface.** Unit tests are for pure logic with
  many cases. No tests for wiring, getters or wording that nothing depends on. A
  test waits for a signal, never for time. A bug fix adds one regression test at
  the highest level that catches the bug.
- **The code explains itself.** No comments in Rust except `// SAFETY:`. The why
  goes into a name, a type, a test name or a page under `docs/`.
- **Lint levels live in `Cargo.toml`.** No `#[allow]`, no `#[expect]`. Fix the
  cause of a warning.
- **No decision records.** Current behaviour lives in the code, in
  `cargo xtask rules` and in the pages under `docs/`. For the reason behind
  something, read `git log` and the pull request. Do not add ADRs or a decision
  log under any name.
- **Root cause first.** Never disable or loosen a test to get past it. When two
  fixes built on the same assumption fail the same check, write the assumption
  down and test it before trying a third.
- **Guard what went wrong.** When a mistake reaches review, add the check that
  would have caught it to `xtask`, a lint or a test, in the same change.
- **Build as if it had always been required.** A new requirement reshapes the
  design; it is not bolted onto the side.
- **Parse at the boundary.** Text from a file, a command or a service becomes a
  type in `mergelint-model` once, at the edge. Inside, wrong states do not
  compile.
- **No secrets** in the repository, in logs or in `Debug` output.

## Commands

```sh
cargo xtask check    # formatting, clippy, tests, then the rules below
cargo xtask rules    # dependency directions, purity, source rules, workflows, pages
cargo run -p mergelint-cli -- rules
```

`cargo xtask check` must print `ok` before a change is handed over.

## Layout

| Path | Holds | May depend on |
| --- | --- | --- |
| `crates/mergelint-model` | the types facts, records and findings are made of | nothing |
| `crates/mergelint-engine` | rules, plugins, presets and their evaluation | model |
| `crates/mergelint-ports` | the traits through which the outside is reached | model |
| `crates/mergelint-config` | `mergelint.toml` read into types | model |
| `crates/mergelint-runtime` | collect, judge, report | model, engine, ports, config |
| `crates/mergelint-cli` | the `mergelint` command; the only place that wires things together | anything |
| `plugins/<name>` | rules and presets | model, engine |
| `adapters/<name>` | the ports one outside system answers | model, ports, outside libraries |
| `crates/mergelint-fakes` | stand-ins for the outside, for tests | no workspace crate; only tests depend on it |
| `xtask` | the checks on this repository | no workspace crate |
| `skills/` | what an agent is told: `mergelint.md` in full, printed by `mergelint skill`, and `mergelint/SKILL.md`, where installers start | nothing; it describes the commands |

`cargo xtask rules` enforces the last column. A new crate under `crates/` gets
a row in `xtask/src/layers.rs` in the same change.

## Changes

- Every change reaches `main` through a pull request: push a branch, open the
  pull request, record the checks on it, have a verifier that did not write
  it record a verdict, and land it with `mergelint land <pull request>`.
  Nothing is pushed to `main` directly; its ruleset requires a pull request
  and refuses deletion and force pushes.
- A pull request from Dependabot is the exception: read its diff and release
  notes without building or running it here, and once that finds nothing
  that breaks and CI passes at its head, merge it on GitHub at that head.
  Running its checks here would build the new versions where the keys are;
  CI builds them on GitHub's machines.
- One change, one behaviour.
- Commit titles are `type: summary` with `feat`, `fix`, `docs`, `chore`,
  `refactor` or `test`. The summary names the behaviour that changes.
- A change to a contract updates its page under `docs/` in place, in the same
  commit. A change to what a command does or prints also updates
  `skills/mergelint.md`. Pages state what is true now, not how it came to be.
- Something undecided goes to [docs/open-questions.md](docs/open-questions.md)
  and leaves it when decided.
