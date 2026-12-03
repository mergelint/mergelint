# A forge as a command

mergelint reads pull requests and writes records on GitHub unless
`mergelint.toml` names a command to do it instead:

```toml
[forge]
command = "mergelint-gitlab --host gitlab.example.com"
```

The command can be written in any language. It is how GitLab, Gerrit, an
in-house review tool or a different way of reaching GitHub is supported without
building mergelint.

mergelint runs the command through `sh`, with the words below added after its
own arguments, in the directory mergelint was run in. A reply goes to standard
output as JSON. Exit `0` means done. Any other exit code is a failure, and what
the command wrote to standard error is shown to the user as the reason.

## `change <reference>`

Print the change the reference names. The reference is whatever the user typed:
a number, a URL, a branch, a full commit hash. Its meaning is the command's to
decide. mergelint turns `HEAD` into the hash of the commit checked out before
it asks.

```json
{
  "head": "4f0c2a1e9b7d3c5a6e8f0b1d2c3a4e5f6a7b8c9d",
  "opened_by": { "name": "octo", "agent": false },
  "title": "fix(list): stop the flicker",
  "body": "## Why\nIt flickered.\n",
  "paths": ["src/list.rs"],
  "ci": [{ "name": "build", "outcome": "passed" }],
  "comments": [
    { "writer": "hubot", "may_record": true, "text": "mergelint-verdict sha=4f0c... verdict=PASS" }
  ]
}
```

| Field | Is |
| --- | --- |
| `head` | the full hash of the change's newest commit |
| `opened_by` | the account that opened the change; `agent` is true for a bot or an app |
| `title`, `body` | the change's title and description; Windows line endings in them are read as plain newlines, as from GitHub |
| `paths` | every path the change touches, from the root of the repository; a renamed file under both its names |
| `ci` | every CI result the forge has for `head`; `outcome` is `passed`, `failed` or `pending` |
| `comments` | every comment on the change, oldest first, with its full text; for a commit that replaces an earlier one after a rebase, that commit's comments too, since mergelint follows `replaces=` only on GitHub |

Every field above is required. Use an empty list, not a missing one. An outcome
that is not one of the three counts as failed. A comment may also carry
`"written"`, when it was written, as a time such as `2026-11-27T04:15:25Z`;
`mergelint stats` measures with it, and a comment without it is left out of
the times. It may carry `"id"`, the forge's id for it, as text or a whole
number; empty or blank text is refused, as such an id names nothing. Each
record in it then names that id as its `comment`, where a rule
given as a command and `can-merge --json` read the records. mergelint does not
edit or fold a comment through a command, so the id is not used otherwise.

`"draft"` (true or false), `"labels"` (a list of names), `"into"` (the branch
the change is to merge into) and `"default_branch"` are optional, false, empty
or unknown when left out; the rules `mergelint/not-draft`,
`mergelint/not-held` and `mergelint/targets-default-branch` read them.
`"onto"` is optional, unknown when left out: the full hash of the commit the
branch the change lands on is at as the change is read, which a rule given as
a command reads and `can-merge --json` gives; one that is not a full hash is
refused. When a rule's command judges the change, `land` reads it before and
after the commands run, and lands nothing when it changed or is left out.
`"approvals"` is optional too, empty when left out: the accounts whose latest
review approves the change, each `{"by": "<account>", "at": "<commit>"}` with
the commit it approves. Give only accounts that may write to the repository
and never the account that proposed the change, as GitHub does;
`mergelint/rules-not-loosened` lets a change that loosens the rules land on
the approval of one of its `people` at the head. `"from_outside"` is optional,
false when left out: true when the change was proposed by an account that may
not write to the repository, so that `mergelint check` runs its checks only
with `--outside`. Leave it out only where nobody else can propose a change.
`"number"` is optional: the change's number, a whole number, which a rule
given as a command reads.
`"state"` is optional, `"open"` when left out: `"closed"` or `"merged"` for a
change that was closed or merged, which mergelint then neither judges nor
records on nor lands. `audit` treats every change `merged` lists as
merged, whatever its `state` says; an entry whose `state` is none of the
three is reported as not judged.
`"behind"` is optional: how many commits of the default branch the head
does not have, a whole number. `mergelint/up-to-date` reads it, and stops
the change when it is left out, since nobody can say the head is current.
`"lines"` is optional too: for each file the change touches, `"path"`, the
lines it adds as `"added"` and the lines it removes as `"removed"`, each
without its leading `+` or `-`, or `"left_out": true` where they cannot be
given. Rules that read the lines a change adds and removes, such as
`mergelint/tests-not-skipped`, stop the change when it is left out.
`"behind"` is not read for a merged change, and `"onto"` is not used for
one, though one that is not a full hash is still refused; `"lines"` is, since `audit`
judges those rules too, and a merged change `merged` gives without them is
stopped by those rules as an open one is.

`"commits"` is optional: how many commits the change is. With it, what
mergelint writes says that a change is the last of several commits. `"base"`,
the full hash of the commit the change is based on, may go with it, and is
then named as `since=` in the records `check` and `verdict` write; a `base`
that is not a full hash is refused. For a
commit that is not a pull request, `paths` should hold what differs from the
default branch, not only what that commit changes.

Two of these carry weight:

- **`may_record`** says whether records in this comment count. Set it to true
  only when the forge itself says the writer can write to the repository. It is
  the one thing that stops a passer-by from recording a verdict; a command that
  sets it to true for everyone removes that. Accounts under
  `[records] writers` count whatever the command says.
- **`paths`** must be complete. When the forge gives only part of them, fail
  instead of printing a partial list: a rule limited to some paths would be
  skipped without anyone knowing.

## `rules`

Print `mergelint.toml` as it is on the default branch, the whole of it, or
`null` when the default branch has none:

```json
{ "text": "extends = [\"mergelint/recommended\"]\n" }
```

mergelint judges by this text rather than by the `mergelint.toml` in the
directory it was run in, so that editing that file in a change does not loosen
the rules the change is judged by. The command asked is the one the default
branch's `mergelint.toml` names, as git has it at `refs/remotes/origin/HEAD`,
so a change that names another command neither runs it nor is answered by it
until it lands. Only where git shows the default branch has no
`mergelint.toml` is the command the one the file in the directory names. Where
git cannot say, because `refs/remotes/origin/HEAD` is not set (`git remote
set-head origin --auto` sets it) or mergelint runs below the top of the
checkout, mergelint runs no command and says why. A reply without
`text` is an error.

## `rules <commit>`

Print `mergelint.toml` as it is at that commit, in the same shape: the whole
of it, or `null` when the commit has none. mergelint asks for it when a change
touches `mergelint.toml`, to tell whether the change loosens the rules; see
"A change that loosens the rules" in [commands.md](commands.md). A command
that answers with the default branch's file instead makes every change look
as if it loosened nothing, so answer for the commit asked.

## `merged <limit>`

Print the changes merged last, newest first, at most `limit` of them.

```json
[
  { "reference": "!42", "change": { "head": "...", "...": "..." } },
  { "reference": "!41", "error": "too large to read" }
]
```

`change` has the shape above. An entry the command could not read whole carries
`error` instead and is reported as not judged. An entry may also carry
`"merged_at"`, when the change was merged, as a time such as
`2026-11-27T04:15:25Z`; `mergelint stats` ends a change's times there when it
has no `landed` record. An entry whose `merged_at` is not such a time is not
read. `"landed_as"`, the full hash of the commit the change is in the default
branch as, lets `stats --compare` split at it; `"landed_ci"`, `passed`,
`failed` or `pending`, is how the CI on that commit went, which `stats`
counts.

## `land <reference> <head> [<method>]`

Merge the change, at exactly the commit `head`, into its base branch; refuse
when its head is no longer that commit, and never force anything. `method` is
`merge`, `squash` or `rebase` when `mergelint.toml` names one. When
`[land] message` is set, or `land` is given `--message-file` or
`--message-command`, standard input holds the title and message the commit
that lands should have, either `null` when mergelint leaves it to the forge;
otherwise, and for `rebase`, standard input is empty. The title is the
change's own, or the first line of the file given or of what the command
printed, with nothing added:

```json
{ "title": "fix(list): stop the flicker", "message": "Mergelint-Record: ..." }
```

Print the commit
the change is in its base branch as:

```json
{ "landed_as": "91be..." }
```

Exit with a status other than zero, and a reason on standard error, when it
was not landed. mergelint calls this only after it judged the change and found
nothing that stops it.

## `ready <reference> <head>`

Mark the change ready for review, when its head is still `head`; refuse
otherwise. A change that is already ready is left as it is. Print nothing.
mergelint calls this only after it judged the change a draft that nothing the
author or a verifier owes stops.

## `record <reference>`

Write a comment on the change. The text of the comment arrives on standard
input; it opens with the records, in an HTML comment. mergelint does not edit
or fold comments through a command. Write it as it is, as an account that
`change` will report with `may_record` true. Print nothing.
