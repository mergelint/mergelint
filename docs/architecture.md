# Architecture

## Flow

```text
collect                 judge                    report
adapters -> facts  ->   rules over facts   ->    findings
(ports)    (model)      (engine, plugins)        (runtime, cli)
```

Everything that touches the outside happens in `collect`. `judge` is pure.

## Crates

| Path | Holds | May depend on | Pure |
| --- | --- | --- | --- |
| `crates/mergelint-model` | `Change`, `Record`, `Verdict`, `Finding`, `RuleId`, `DeclaredRule`, `Question`, `Likelihood` | nothing | yes |
| `crates/mergelint-engine` | `Plugin`, `Registry`, `Ruleset`, `evaluate`, `next` | model | yes |
| `crates/mergelint-ports` | `ChangeSource`, `RulesSource`, `MergedSource`, `RecordWriter`, `Lander`, `Checkout`, `Runner`, `PassCache`, `Oracle`, `RuleCommand`, `Releases`, `Installer` | model | yes |
| `crates/mergelint-config` | `mergelint.toml` into `Config` | model; `serde`, `toml` | yes |
| `crates/mergelint-runtime` | `judge`: resolve the rules, collect, ask, evaluate. `audit`: the same over merged changes. `check`: run the checks, record the result | model, engine, ports, config | yes |
| `crates/mergelint-cli` | the `mergelint` binary | anything | no |
| `plugins/<name>` | rules and presets | model, engine | yes |
| `adapters/<name>` | the ports one outside system answers | model, ports; any outside library | no |
| `crates/mergelint-fakes` | stand-ins for tests: an HTTP service, an executable, GitHub's replies | `serde_json`; only tests may depend on it | no |
| `xtask` | repository checks | no workspace crate | no |

Pure means the crate names no `std::fs`, `std::process`, `std::net`, `std::env`,
`std::thread`, `std::time` or `std::io`, and depends on no library outside its
row. `cargo xtask rules` checks both, and the dependency column, from
`cargo metadata` and the sources. The table it enforces is
`xtask/src/layers.rs`.

Two consequences are the point of the table:

- A plugin cannot do I/O. A rule sees a `Change` and its options and returns
  messages; there is nothing else in reach.
- An adapter cannot judge. It cannot see the engine.

Only `mergelint-cli` knows which plugins and adapters exist. It builds the
`Registry` in `crates/mergelint-cli/src/plugins.rs`.

## Plugins

A plugin is a name, rules and presets:

```rust
pub fn plugin() -> Plugin {
    Plugin {
        name: "pstack",
        rules: vec![RuleDefinition {
            name: "author-not-verifier",
            summary: "No verdict at the change's head, and none it builds on, comes from the change's author.",
            options: &[],
            reads: &[],
            judgment: Judgment::Facts(author_not_verifier),
        }],
        presets: vec![PresetDefinition { name: "recommended", levels: &[/* ... */] }],
    }
}
```

- A rule's id is `<plugin>/<name>`. The registry builds it, so a plugin cannot
  define a rule outside its own name. Two plugins defining the same id is an
  error.
- A rule judges in one of two ways. `Judgment::Facts` is a function from the
  change and the rule's options to what it found: a message, who owes the fix
  (the author, a verifier, or nobody here) and what they do. `mergelint next`
  is computed from those. `Judgment::Answer` is a yes/no
  question about a part of the change; the engine turns the answer into a
  finding by fixed thresholds (yes at 0.7 or more, no at 0.3 or less, a warning
  in between, or when no oracle is configured or it gave no answer).
- A rule declares each of its options as a `Leeway`, which gives its kind,
  its value when left out, and which way of changing it loosens the rule:
  `AtMost`, a number that loosens as it rises, where one below 0 counts as
  0; `Allows`, a flag that loosens
  when it turns `true`; `Lets`, names joined by commas, each one more letting
  more through; `Holds`, names each holding a change, so that one taken out
  loosens. An option a rule does not declare, or of the wrong kind, is
  refused when the rules are resolved. One left out, or a list naming
  nothing, reaches the rule as its declared value, and
  `mergelint/rules-not-loosened` compares an option before and after only
  the way its `Leeway` says.
- A rule names in `reads` the facts beyond the change it reads:
  `Fact::Behind`, how many commits of the default branch its head lacks;
  `Fact::Lines`, the lines it adds and removes; and `Fact::Loosening`, what
  its own `mergelint.toml` loosens of the default branch's.
  They are collected only while a rule in force reads them, so a
  repository that turns none on asks for nothing more. `audit` collects
  `Fact::Lines` alone, and names the rules that read the other two, since a
  change already landed has neither.
- A preset is a list of rule ids and levels. It may name rules of other plugins.
- Every rule is off until a preset the repository extends, or the repository's
  own `[rules]`, gives it a level. The repository's level wins over a preset's.

Plugins in this repository:

| Path | Name | Holds |
| --- | --- | --- |
| `plugins/mergelint` | `mergelint` | rules any process needs; `mergelint/recommended` |
| `plugins/pstack` | `pstack` | pstack's conventions; `pstack/recommended` |

A plugin's tests may use another plugin; its code may not.

## Where a rule comes from

| Source | For | Written as | State |
| --- | --- | --- | --- |
| A plugin in this repository | conventions many teams share | Rust, compiled into the binary | built |
| The repository's `mergelint.toml` | a team's own rules | a condition over facts, or one yes/no question, with `require` or `ask`; no code | built |
| A command the repository names | what a condition cannot express | named in `mergelint.toml` with `run`, in any language; the change as JSON on standard input, findings as JSON on standard output; see [rule-command.md](rule-command.md) | built |

A rule from any source has an id, a level and findings, and is listed, turned
off and reported the same way. A rule declared with `require` or `ask` stays
pure. A command is trusted like the commands under `[checks]` and is the one
kind of rule that runs outside the engine. Plugins are not loaded at run time.

## Skills

What an agent is told lives under `skills/` at the root of the repository.
`skills/<name>/SKILL.md`, one folder per skill, is where the `skills` CLI of
skills.sh looks, so `npx skills add mergelint/mergelint` finds them for any
agent it supports. `.claude-plugin/` makes the same folder a Claude Code
plugin, and `plugin.json` at the root makes it a Codex plugin; neither holds a
skill of its own. What they install comes from the repository as it is, which
may be ahead of the binary installed, so it is only where to start, and the
binary prints the rest.

| Path | For |
| --- | --- |
| `skills/mergelint/SKILL.md` | where to start: when mergelint applies, installing it, and `mergelint skill` |
| `skills/mergelint.md` | using the commands: as the author, as a verifier, before merging; built into the binary and printed by `mergelint skill` |

The two give the same name and description, which `cargo xtask rules`
checks. A skill describes commands that exist. A change to a command's
behaviour or output updates `skills/mergelint.md` in the same commit.

## Adapters

An adapter implements, for one outside system, the ports that system answers.

| Path | Port | Reaches |
| --- | --- | --- |
| `adapters/command` | `ChangeSource`, `RulesSource`, `MergedSource`, `RecordWriter`, `Lander` | whatever forge an executable named in `mergelint.toml` speaks for, over JSON; see [forge-command.md](forge-command.md) |
| `adapters/github` | `ChangeSource`, `RulesSource`, `MergedSource`, `RecordWriter`, `Lander`, `Releases` | a pull request or a commit with its comments, files, CI results and approvals, the commit the branch it lands on is at, how far its head is behind the default branch and the lines it adds and removes; the default branch's `mergelint.toml`; the changes that landed last; writing a comment, completing the one just written, and folding outdated ones; merging a pull request or moving the default branch to a commit; marking a draft pull request ready for review. One set of queries, sent either with a token over HTTP or through `gh api` |
| `adapters/local` | `Checkout`, `Runner`, `PassCache`, `RuleCommand`, `Installer` | this machine: the commit checked out, whether it is clean, the tree of its files and the files the work touches, through git; a command, through `sh`; passes remembered under `.git/mergelint/`; a rule's own command, given the change on standard input |
| `adapters/jev` | `Oracle` | TypeSafe's Jev over HTTP: one question as one Noul, the probability of yes back |

Ports that exist: `ChangeSource` (a change and its records, by reference,
and, asked only when a rule in force reads them, how many commits of the
default branch its head lacks and the lines it adds and removes),
`RulesSource` (the `mergelint.toml` on the default branch, or at a commit),
`MergedSource` (the changes merged last),
`RecordWriter` (a comment onto a change, completing the comment just written,
folding comments that are outdated), `Lander` (a change onto the default
branch, at exactly one commit, and a draft marked ready for review), `Checkout` (the commit checked out,
whether it is clean, the tree of its files or of a commit, the key of the
files under some paths in a tree, a change replayed on another base, and the
files the work touches since it left the default branch), `Runner` (a
command and whether it passed), `PassCache` (which checks passed on which
tree), `Oracle` (the likelihood that a question's answer is yes) and
`RuleCommand` (a rule's own command and the findings it gives), `Releases`
(the newest release of mergelint and its files) and `Installer` (a binary put
in place of the running one, once its checksum and its version hold). Ports are added when
a command needs them, and each new outside system is one more folder under
`adapters/`.

A forge can also be added from outside this repository, without building
mergelint: `[forge] command` names an executable and `adapters/command` talks
to it. Adapters for the forges most teams use live here.

## Configuration

`mergelint.toml`, at the root of the repository that uses mergelint:

```toml
extends = ["mergelint/recommended", "pstack/recommended"]

[rules]
"pstack/pr-body-format" = ["error", { max_lines = 60 }]
"pstack/author-not-verifier" = "error"
"pstack/description-says-why" = "warn"

[checks.test]
run = "pnpm vitest run"
```

- `extends`: presets, applied in order.
- `[rules]`: a level (`off`, `warn`, `error`), or a level and options.
- `[checks.<name>]`: a command that checks the repository. One that names no
  paths always runs. One with `when = { paths = [...] }` runs for
  `mergelint check <change>` when the change touches one of them, and for
  `mergelint check` when the work in the checkout does, since it left the
  default branch. With `reuse = "paths"` as well, a pass is remembered for
  the files under those paths alone, and holds across a rebase that brings
  nothing under them.
- `[records] prefix`: the first word of this repository's records, `mergelint`
  when left out.
- `[records] writers`: accounts whose records count besides those that can
  write to the repository.
- `[records] reverify`: `since-last-verdict` lets a verdict build on an
  earlier one and cover what changed since.
- `[records] carry`: `same-patch` lets a verdict carry across a rebase that
  leaves the change exactly the same.
- `[budget]`: how much the last changes may spend, which
  `mergelint stats --check` weighs them against.
- `protect`: the files the process stands on, besides `mergelint.toml`,
  which is always among them; a change that touches one is verified at the
  deepest depth.
- `[[verify]]`: the depths a change can be verified at, lightest first, each
  with the paths it is for and what it asks of the verifier.
- `[land] method`: how `mergelint land` merges a pull request.
- `[land] message`: what the commit that lands says: `records`, the records
  the change was judged by as trailers; `pull-request`, its title and
  description with those trailers. `land --message-file`, or a command
  given to `land --message-command`, gives one for a single landing instead.
- `[forge] command`: an executable that reads changes and writes records in
  place of GitHub.
- `[oracle]`: which oracle answers the rules that ask, and which model. Never
  its key; see [commands.md](commands.md).

Unknown keys are refused. This file is the one place that says which rules are
in force.

The copy that judges a change is the one on the default branch, as the forge
has it: `can-merge`, `next`, `land`, `audit` and the commands that record read
it there, so a change that edits `mergelint.toml` is judged by the rules it
would replace, and its own count once it lands. Only `[checks]` come from the
checkout, because `mergelint check` runs the checks the change brings; a
change that weakens a check still passes it, and `mergelint/rules-not-loosened`
keeps it from landing until a person merges it or approves it. To find the
forge, mergelint first reads `[forge]` from the default branch's
`mergelint.toml` as git has it here, at `refs/remotes/origin/HEAD`, or from
the directory's file only when git shows the default branch has none. It then
reads the default branch's file from that forge, and that file decides.
Where git cannot say, because `refs/remotes/origin/HEAD` is not set or
mergelint runs below the top of the checkout, a
`mergelint.toml` that names a `[forge] command` is refused rather than run, and
one that names none reaches GitHub. So a change that names a `[forge] command`
of its own is not answered by it, nor runs it, until it lands. Until the default branch has a
`mergelint.toml`, the one in the directory judges. When it cannot
tell which repository this is, mergelint judges nothing rather than judge by
the file in the directory.

### Rules a repository declares

```toml
[rule."team/migration-needs-plan"]
summary = "A migration comes with a plan."
when    = { paths = ["db/migrations/**"] }
require = { heading = "Migration plan" }

[rule."team/changelog-with-code"]
summary = "A change to the code says so in the changelog."
when    = { paths = ["src/**"] }
require = { paths = ["CHANGELOG.md", "changes/**"] }

[rule."team/workflows-by-a-person"]
summary = "A person approves a change to the workflows."
when    = { paths = [".github/workflows/**", "install.sh"] }
require = { approval = ["alice", "bob"] }

[rule."team/title-says-what-changes"]
summary = "The title says what behaviour changes."
level   = "warn"
ask     = "Does this title say what behaviour changes?"
about   = "title"
```

- The name is `<yours>/<name>`. The first part may not be the name of an
  installed plugin.
- `summary` is required.
- `level` is `error` when left out. An entry under `[rules]` for the same id
  overrides it, as for any rule.
- `when.paths` limits the rule to changes that touch a matching path. A pattern
  is matched against the whole path from the root of the repository: `*` and
  `?` stay within one folder, `?` is one character whatever script it is in,
  `**` spans folders. Without `when`, the rule applies to every change.
- Exactly one of:
  - `require = { heading = "..." }`: the description has a heading of that
    name, at any level. Every line that begins with `#` counts, one inside a
    block of code or a comment too; see
    [open-questions.md](open-questions.md).
  - `require = { paths = [...] }`: the change also touches a path one of
    these patterns matches, matched as `when.paths` is. With `when`, a change
    to some files comes with a change to others: the code with the
    changelog, a schema with its migration.
  - `require = { approval = [...] }`: one of these people approves the
    change on the forge at its head, read as the approvals of
    `mergelint/rules-not-loosened` are; see
    [commands.md](commands.md#a-change-that-loosens-the-rules). Until one
    does, it is owed by nobody, `land` refuses, and a person can still merge
    it on the forge. A commit without a pull request has no approvals.
    `mergelint doctor` warns when the account GitHub is reached as is one of
    them.
  - `ask = "..."`: a yes/no question, judged like any rule that asks. `about`
    is `title`, `body` or `description` (both; the default). `otherwise` is the
    message when the answer is no.
  - `run = "..."`: a command that reads the change as JSON and prints its
    findings, with `at = "land"` only when the change lands or
    `can-merge --at land` judges it as `land` would; see
    [rule-command.md](rule-command.md).

A declared rule with `require` or `ask` is data the engine interprets; it runs
no code and stays pure. One with `run` has its command run before judging, as
an oracle is asked, and the engine judges what it printed.

## Repository checks

`cargo xtask check` is the one check `mergelint.toml` declares, and
`.github/workflows/ci.yml` runs it on every pull request and on `main`, on a
Linux runner that holds no secret of the repository. `main`'s ruleset requires
it to pass. `.github/workflows/mergelint.yml` judges each pull request with the
newest release, by the rules on the default branch, and writes what
`can-merge` and `next` say to the run's summary, as of the last time it ran,
when the pull request was opened, reopened, marked ready or pushed to; it fails
when mergelint is not installed or answers neither 0 nor 1, and never because
a change cannot merge yet, so it never holds `mergelint/ci-passes` against
itself. CodeQL's
default setup scans the code, and Dependabot proposes newer dependencies and
actions each week. `cargo xtask check` runs
`cargo fmt --check`, clippy with warnings denied,
clippy again on library and binary code with `unwrap`, `expect` and `panic`
denied, the tests, then `cargo xtask rules`:

- dependency directions and outside libraries, per the table above
- purity of the pure crates
- no comments in Rust other than `// SAFETY:`
- no lint levels set in code
- every workflow under `.github/workflows`, `.yml` or `.yaml`, runs its steps
  in bash with `pipefail`: read as YAML, however it is spelled, it sets
  `defaults: run: shell: bash`, and no job's `defaults` and no step's `shell`
  names anything but `bash`, so a failed command in a pipe fails its step
- in the pages under `docs/` and `skills/` and at the root, every block of
  code is closed by a fence on a line of its own
- the release targets are named alike by the release workflow, `install.sh`
  and `mergelint update`, and every manifest states the same version; see
  [releasing.md](releasing.md)
