# A rule as a command

A rule a repository declares in `mergelint.toml` can name a command that
judges the change, for what a condition over facts cannot express:

```toml
[rule."team/merged-compiles"]
summary = "The change compiles merged onto the default branch."
when    = { paths = ["src/**"] }
run     = "scripts/merged-compile"
```

The command can be written in any language. mergelint runs it through `sh`,
in the directory mergelint was run in, before it judges, wherever rules are
judged: `can-merge`, `next`, `ready`, `land`, the `now:` line of the
commands that record, and `audit` for each change it reads; one with `at = "land"`, below,
only in `land` and `can-merge --at land`. It runs only for a change that
`when.paths` takes, and its findings stand at the rule's level. Nothing stops
a command that does not finish: like a check, it is waited for.

Without `at`, it runs every time a change is judged, from the start: an agent that asks
`next` again and again waits for it each time, and `audit` runs it once for
each change it reads. Nothing of it is remembered. Keep a rule's command to
what answers at once, such as reading the description or the paths, and put
what takes minutes, such as building the change merged onto the default
branch, under `[checks]`, whose passes are remembered for the files they ran
on. A command may also remember its own answers, by the head and the base it
is given.

A command that has to judge the change as it is about to merge, and costs
too much to run on every judgment, can be left for `land`:

```toml
[rule."team/merged-compiles"]
summary = "The change compiles merged onto the default branch."
run     = "scripts/merged-compile"
at      = "land"
```

It then runs when `land` judges the change, just before it merges, and its
findings stand at the rule's level there: an error stops the landing. Once
the commands have run, `land` reads the change again and judges it once
more. A head that moved meanwhile lands nothing, and neither does a branch
it lands on that moved, since the command judged the merge onto the branch
as it was, the commit it reads as `onto`. Their answers are kept when what
they read below is as it was; when it changed, a description edited or a
record written for instance, every command that judges the change runs once
more on it as it is then, whether or not it waits for `land`, and when it
changed again by the time they finish, nothing lands. It
runs too when `can-merge --at land` judges the change as `land` would.
Everywhere else, `can-merge` without `--at land`, `next`, `ready`, the `now:`
lines and `audit`, it is not run, and the rule gives a warning instead:

```text
warn   team/merged-compiles  not judged here: `scripts/merged-compile` runs only in `mergelint land` and `mergelint can-merge --at land`
```

So `can merge` before landing means that what is judged before landing found
nothing; `land` can still refuse, and prints why. `mergelint can-merge
<change> --at land` judges the change as `land` would, running these
commands too, and merges nothing: a way to try them before landing. `at`
takes `land` only, and only on a rule with `run`.

The command line is taken from the `mergelint.toml` that judges, the default
branch's once it has one, so a change does not choose which commands judge it
by editing its own. It runs in the checkout, though, so a script it names is
the change's own copy: a change that edits that script changes how it is
judged, as a change that edits what its checks run does. To judge with the
default branch's copy as this checkout last fetched it, have the command run
that copy and pass the change on to it, for instance
`run = 'sh -c "$(git show origin/HEAD:scripts/merged-compile)"'`; piping the
script into `sh` would leave it reading its own text instead of the change.
Until the default branch has a `mergelint.toml`, the one in the directory
names the commands too.

## What the command reads

The change, as JSON on standard input:

```json
{
  "rule": "team/merged-compiles",
  "head": "4f0c2a1e9b7d3c5a6e8f0b1d2c3a4e5f6a7b8c9d",
  "author": "worker",
  "title": "feat: add search",
  "body": "## Why\n...",
  "paths": ["src/search.rs"],
  "span": { "base": "9a1b...", "commits": 2 },
  "ci": [{ "name": "build", "outcome": "passed" }],
  "records": [
    { "kind": "checks", "sha": "4f0c...", "by": "octo", "passed": true, "...": "..." },
    {
      "kind": "verdict", "sha": "4f0c...", "by": "verifier", "verdict": "PASS", "...": "...",
      "fields": { "sha": "4f0c...", "verdict": "PASS", "by": "verifier", "model": "small" }
    }
  ]
}
```

It also carries `draft`, `labels`, `into`, the branch a pull request merges
into, `default_branch`, and `onto`, the full hash of the commit the branch
the change lands on was at when it was read, the last three `null` when
unknown; `number`, the
change's number, such as a pull request's, `null` for a commit on GitHub,
and through a `[forge] command` the whole number it gives, or `null`; and
`state`, `open`, `closed` or `merged`, which is `merged` for each change
`audit` reads, so a command can leave alone what has already landed. For
those, `onto` is `null`: where the branch is now says nothing of where it
was when the change landed.

`title` and `body` come with plain newlines, a description written with
Windows line endings included.

`span` is `null` when the forge does not say what the change runs since, and
its `base` may be `null`. A record is given as `can-merge --json` gives one;
see `mergelint can-merge` in [commands.md](commands.md). Its `kind` is
`submit`, `checks`, `verify-start`, `verdict` or `landed`; `checks` adds
`passed`, `verdict` adds `verdict`, `verify-start` adds `from` and `landed`
adds `as`. Its `fields` hold every `key=value` of its line as written, keys
mergelint does not know included and a value in quotes without them, so a
rule can read what a tool of the repository's own writes into records, such
as which model gave a verdict.

## What the command prints

Exit `0` and print its findings as JSON, none when the change holds:

```json
{
  "findings": [
    { "message": "it does not compile merged", "action": "fix it on the new base" },
    { "message": "the merge queue is paused", "owed_by": "nobody" }
  ]
}
```

`owed_by` is `author` when left out, or `verifier` or `nobody`. A finding owed
by the author or a verifier needs an `action`, the one thing that answers it.

A command that exits with another code, prints something that is not this
JSON, or gives a finding without what it needs, could not judge the change:
that is a finding at the rule's level, owed by nobody, with what went wrong,
so an `error` rule stops the merge rather than let it pass unjudged. What the
command wrote to standard error is in the message.
