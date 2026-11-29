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
judged: `can-merge`, `next`, `land`, the `now:` line of the commands that
record, and `audit` for each change it reads. It runs only for a change that
`when.paths` takes, and its findings stand at the rule's level. The command is
the one in the `mergelint.toml` that judges, the default branch's, so a
change cannot add one that runs on itself.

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
    { "kind": "checks", "sha": "4f0c...", "by": "octo", "passed": true },
    { "kind": "verdict", "sha": "4f0c...", "by": "verifier", "verdict": "PASS" }
  ]
}
```

`span` is `null` when the forge does not say what the change runs since, and
its `base` may be `null`. A record's `kind` is `submit`, `checks`,
`verify-start`, `verdict` or `landed`; `checks` adds `passed`, `verdict` adds
`verdict`, `landed` adds `as`.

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
