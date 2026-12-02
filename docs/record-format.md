# Record format

A record is one line of text that says something happened to a change at a
specific commit. Records are the only evidence rules accept.

## Where records live

- On a pull request: in a comment on it, as described under "In a comment"
  below.
- On a commit: in a comment on the commit, in the same form. A repository that
  uses no pull requests records there, and a pull request also counts the
  records on its head commit.
- After a change merges: trailers on the commit that lands on `main`, one
  `Mergelint-Record:` trailer per record the change was judged by, when
  `[land] message` asks for them. They are written for people and tools that
  read the history; mergelint does not read them back.

Nothing else stores them. Where a change stands is computed from its records
each time it is asked.

## In a comment

A comment holds records in one of two places:

- An HTML comment that opens the text, one record per line. This is what the
  commands write. It does not show when the comment is rendered, so the rest of
  the comment is free for people:

  ```text
  <!--
  mergelint-submit sha=4f0c... by=worker
  mergelint-checks sha=4f0c... result=pass
  -->
  ### ✅ Checks passed
  ...
  ```

- Or the first line of the text, as it is.

Nothing else in a comment is read. A record quoted lower down, in a reply or an
example, is not a record.

What the commands write below the records says, in words and a table, what was
run on which commit and how it went. It is for readers. Rules read the records
and nothing else.

## Lines

```text
mergelint-submit sha=<sha> by=<name>
mergelint-checks sha=<sha> result=<pass|fail> check=<name> since=<sha> replaces=<sha> ms=<milliseconds>
mergelint-verify-start sha=<sha> by=<name> from=<name>
mergelint-verdict sha=<sha> verdict=<verdict> by=<name> since=<sha> depth=<name> after=<sha>
mergelint-landed sha=<sha> as=<sha> by=<name>
```

- The first word is `<prefix>-<kind>`. The prefix is `mergelint` unless
  `[records] prefix` in `mergelint.toml` names another. A line with another
  prefix or another kind is not a record and is left alone.
- The rest is `key=value` pairs separated by single spaces. A key is not
  empty, has no spaces and appears once. A value is not empty. One that holds
  a space, or begins with a double quote, is written in double quotes, inside
  which `\"` stands for a quote and `\\` for a backslash:
  `evidence="notes for the head.md"`. A value that begins with a quote and
  does not close it, goes on after its closing quote, or has a backslash
  before anything else makes the line one that does not hold together, as
  does an empty `""`. The values mergelint writes need no quotes.
  mergelint 0.2.3 and older do not read quotes: there, a quoted value that
  holds a space makes the line one that does not hold together.
- `sha` is required: the full commit hash, 40 or 64 lowercase hex digits. An
  abbreviated hash is not accepted.
- `since=<sha>` names the commit the change runs since: the record is about
  everything after that commit up to `sha`. `check` and `verdict` write it on
  their `checks` and `verdict` records whenever the forge says what the change
  is based on, so a record says by itself how far back it reaches. GitHub says
  it for a commit, where a commit judged alone runs since its first parent.
  For a pull request it is where the head left the base branch, and it is
  asked for only where the repository lets verdicts carry across a rebase,
  which replays a change from it.
  `audit` reads it from the newest `verdict` record at a commit, or from the
  newest `checks` record when the commit has no verdict. It is optional and
  says nothing on a record of another kind, but wherever it is given it has to
  be a full hash for the line to hold together.
- `check=<name>` on a `checks` record says the record is about that one check
  of `mergelint.toml` alone; without it, a `checks` record is about every
  check the change needs. `check <change>` writes one such line for each
  check it ran or took an earlier pass for, then the line about every check,
  which is the newest; `check <change> --only` writes only the lines about
  one check each, so checks that run on
  different machines are recorded where they ran. On a record of another kind
  it does not hold together.
- `ms=<milliseconds>` on a `checks` record says how long the check took, in
  whole milliseconds, or, on the line about every check, how long all those
  that ran took together. A check not run again, because it had passed on
  the same files, has no `ms=`. `stats` sums them, and a rule given as a
  command is given them; no rule of mergelint's reads them. On a record of
  another kind it does not hold together. A key a reader does not
  know is left alone, so an older mergelint reads these lines too.
- `replaces=<sha>` on a `checks` record names an earlier commit that this one
  is exactly the same change as: replaying that commit's change, from the base
  its verdict names, on the base this one has gives this commit's files.
  `check <change>` writes it after doing that replay, and never otherwise. It
  is what lets a verdict carry across a rebase; see "Carrying a verdict across
  a rebase" in [commands.md](commands.md). The newest `checks` record at a
  commit that names one decides. For a commit without a pull request, the
  records of the commit named are read together with this one's, and so on
  back through at most ten commits.
- `as=<sha>` on a `landed` record is required: the commit the change is in its
  base branch as. It equals `sha` when the default branch was moved forward to
  the commit, and is the merge commit when a pull request was merged. `land`
  writes the record after landing. No rule reads it; it says that the change
  landed through `mergelint land`, and where it went.
- `from=<name>` on a `verify-start` record says whom the head is taken over
  from. It counts when that is who had the head when the record was written;
  otherwise the record is a plain start. Whoever started first has the head
  until a `verdict` record at the same commit, or until a start that takes it
  over from them.
- `after=<sha>` on a `verdict` record names an earlier commit of the same
  change that carries a verdict: this verdict is about what changed since that
  commit and builds on the verdict there. `verdict` writes it where the
  repository lets verdicts build on earlier ones and the forge says that commit
  lies behind the head. The `depth=` beside it is the depth of what changed
  since. See "Verifying again after a verdict" in [commands.md](commands.md).
- `depth=<name>` on a `verdict` record names the depth the change was to be
  verified at when the verdict was given, one of the depths `[[verify]]` lists
  in `mergelint.toml`. `verdict` writes it when a depth takes the change. A
  verdict without it was asked for everything. It is lowercase words joined
  by hyphens wherever it is given.
- Keys a kind does not know, such as `evidence=<path or url>`, are allowed.
  No rule of mergelint's reads them; they are kept as written, with every
  other key of the line, in the `fields` a rule given as a command and
  `can-merge --json` are given, so a tool of the repository's own can write
  them and a rule of its own can read them back.

A line that starts like a record and does not hold together is not a record.
It is kept as a rejected line, and `mergelint/records-hold-together` reports it
with the reason.

## Whose records count

A record counts only when the account that wrote the comment can write to the
repository: its owner, a member of the organisation that owns it, or a
collaborator. `[records] writers` in `mergelint.toml` names more accounts, such
as the app an agent or CI comments through. A record from anyone else is a
rejected line and is reported.

This is not a rule and cannot be turned off. Anyone may comment on a public
pull request; only those the repository already trusts may say it was verified.

## Who a record is by

- With `by=<name>`: the agent of that name. A `by=` that is not a name of
  letters, digits, hyphens, underscores and dots, or that begins with a
  hyphen, makes the record one that cannot be read.
- Without it: the account that wrote the comment.

The author of a change is the `by` of its newest `submit` record. Without one,
it is the account that opened the pull request. For a commit without a pull
request, it is the account the forge links to the commit's author, or else the
author's name as the commit gives it; whoever makes a commit chooses both.
A verdict from that account that names nobody is the author's own, whether
the account is a person's or a bot's. So is a verdict that names the author
with `by=`, whichever account wrote it: a person who opens a pull request
and records a verdict under their own name has verified their own change.
`pstack/author-not-verifier` compares names without regard to letter case,
as GitHub compares logins.

Records are read in the order they were written. Records on a pull request and
on its head commit are put in one order by the time the forge gives each
comment, which is to the second; of two written in the same second, the one on
the pull request comes first.

Names are declared, not proven. Agents that share one account are told apart
only by the names they give, and mergelint takes those names as written. The
account is checked; the name is not. Whoever can write records can claim any
name.

## Verdicts

| Value | Meaning | Passes |
| --- | --- | --- |
| `PASS` | verified, nothing to add | yes |
| `PASS+NOTES` | verified, with notes that do not block | yes |
| `FAIL` | verified, and it does not hold | no |
| `cannot-run` | the verifier could not run what it needed | no |
| `not-run` | the verifier did not try | no |

Only `PASS` and `PASS+NOTES` pass. A verdict that could not run is never a pass.

## Covering the head

A record covers the head when its `sha` is the head. Where `carry =
"same-patch"` lets a verdict carry across a rebase, a verdict at the commit
the head replaces, by the head's `replaces=`, covers it too; see "Carrying a
verdict across a rebase" in [commands.md](commands.md).
