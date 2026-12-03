# Commands

| Command | Does | State |
| --- | --- | --- |
| `mergelint audit [--limit <n>]` | judges the last changes that reached the default branch, with or without a pull request, by today's rules and counts what stops them | built |
| `mergelint stats [--limit <n>] [--json] [--compare <commit> \| --check]` | how the last changes that reached the default branch went: verdicts that failed first, how long from the first checks to landing, the files most touched, what the checks cost and catch, reverts, CI that failed after landing; split at a commit, or weighed against a budget | built |
| `mergelint can-merge <change> [--json] [--at land]` | judges one change by the rules in the default branch's `mergelint.toml` | built |
| `mergelint check [--only <names>] [--fresh] [--show]` | runs the checks in `mergelint.toml` on this checkout as it is; records nothing | built |
| `mergelint check <change> [--by <name>] [--replaces <commit>] [--only <names>] [--fresh] [--show] [--outside]` | runs them on the change's head and records the result, and with `--by` who the author is | built |
| `mergelint submit <change> --by <name>` | records who the author of the change is | built |
| `mergelint verdict <change> <verdict> [--by <name>] [--notes <file>] [--whole] [--head <commit>]` | records a verdict at the change's head, with what was verified | built |
| `mergelint verify-start <change> --by <name> [--take-over]` | records that a verifier has started on the change's head, so that another one waits | built |
| `mergelint ready <change>` | marks a draft pull request ready for review once nothing the author or a verifier owes is left | built |
| `mergelint land <change> [--by <name>] [--message-file <file> \| --message-command <command>] [--head <commit>] [--onto <commit>]` | judges the change and, only when it can merge, merges it at exactly the head it judged; records that it landed | built |
| `mergelint init [--extends <preset>]... [--check <name>=<command>]...` | writes a first `mergelint.toml` | built |
| `mergelint doctor` | says what is set up here and what to fix | built |
| `mergelint next <change> [--as author\|verifier] [--by <name>] [--json]` | the one next thing to do for the change | built |
| `mergelint rules` | lists the rules and presets the installed plugins define | built |
| `mergelint update [--check]` | installs the newest release in place of the running one | built |
| `mergelint skill` | prints the skill for agents, as this version has it | built |
| `mergelint --version` | prints the version | built |
| `mergelint help [<command> \| config]` | prints how every command is used, or only `<command>`, as `mergelint <command> --help` does; `config`, every key `mergelint.toml` can hold | built |
| `mergelint why <change>` | explains each finding | planned |
| `mergelint status` | where every open change stands | planned |
| `mergelint answer` | records a verifier's answer to a question a rule asks | planned |
| `mergelint approve` / `reject` | a person's decision where the forge has no review to give it, through a path only a person has; see [open-questions.md](open-questions.md) | undecided |
| `mergelint dashboard` | the same facts in a terminal UI | planned |

## What a change is

Every command that takes a `<change>` accepts either of:

- **A pull request**: its number (`7` or `#7`), its URL, or the name of its
  branch. A branch means the pull request opened most recently from a branch
  of exactly that name in the repository itself, open or not. A pull request
  opened from a fork is never found by its branch: anyone can open one under
  any name. The newest thousand pull requests opened under a name are looked
  through; when the repository's own is not among them, name it by its number.
  A pull request that is closed or merged is not judged, recorded on or
  landed: the command says so and exits `3`. `audit` and `stats`, which read
  what was merged, read it all the same.
- **A commit**: its full hash, its URL, or `HEAD` for the commit checked out
  here. An abbreviated hash is not accepted. The commit has to be pushed:
  mergelint reads and writes on the forge.

An empty argument, or a name that cannot be a branch, is refused before the
forge is asked anything. It is never read as "whichever change is newest".
An option a command does not know, with one hyphen or two, is a usage error,
and so is an option that takes a value and is followed by another option:
`--by --whole` names nobody. `--help` or `-h` anywhere after a command is
the exception: it prints how that command is used and runs nothing, though
an empty argument beside it is still refused first. Before a command, as in
`mergelint --help land`, it does the same as `mergelint help land`.

The paths of a change are every path it touches. A file that was renamed counts
under both names, the one it has and the one it had, so moving a file out of
the place a rule or a depth is about does not take the change out of it.

A commit needs no pull request. It stands for everything between the
repository's default branch and itself: when three commits were pushed to a
branch, naming the last one names all three, as a pull request would. So:

- Its paths are the files that differ between the default branch and the
  commit. A rule limited to some paths applies when one of them differs, in
  whichever commit on the way that happened. A file changed and then changed
  back does not differ, as on a pull request.
- Its title and description are the message of the commit that was named, the
  last one.
- Its records live in comments on that commit, written and trusted by the same
  rules as on a pull request. A record on an earlier commit is about that
  commit, and a new commit needs its own. Where the repository lets a verdict
  build on an earlier one, the records on the commits it grew from are read
  too, so one of them that cannot be read is reported at the head as well, as
  it would be in a pull request's thread; see "Verifying again after a
  verdict".
- The record `check` or `verdict` writes names the commit the change runs
  since as `since=`. When the change is more than one commit, the comment says
  so in words too: how many, and since which one.

A commit that is already in the default branch has nothing between the two and
is judged alone, from the files it changes itself. So is a commit that shares
no history with the default branch. When the commits on the way
change 300 files or more, which is all the forge lists between two commits,
the change is not judged; open a pull request for it. A long-lived branch far
ahead of the default branch meets this limit. This is how a repository
that pushes without pull requests is judged.

The two meet in one place. A record is about a commit, so a pull request is
judged from the comments on it and the comments on its head commit together,
in the order they were written; and a commit that is the head of a pull request
is judged as that pull request, when the pull request is in the same repository,
was not opened from a fork, and is to be merged into the default branch. A pull
request stacked on another branch covers only its own part, so the commit is
judged as everything since the default branch. A pull request from a fork never stands in for
a commit: whoever opens one chooses its title, its description and its base. A record is written where it was asked for: on
the pull request for a pull request, on the commit for a commit.

To stop a change before it reaches `main` without a pull request: push the
commit to a branch, record on the commit, and let `mergelint land` move `main`
forward to exactly that commit once it can merge. The hash does not change, so the records
still cover it. Pushed straight to `main`, a commit can only be judged after
the fact.

## How deep a change is verified

A repository says in `mergelint.toml` how deep each kind of change is to be
verified. Without it every change is asked for everything, and nothing below
applies.

```toml
[[verify]]
name = "none"
only = ["**/*.lock"]

[[verify]]
name = "light"
only = ["docs/**", "**/*.md"]
ask  = "Read the diff without running anything: is each changed sentence true of the code, and does each changed test check what its name says?"

[[verify]]
name = "full"
ask  = "Read the diff against what the messages claim, then try for real, in a checkout of the head, the three things most likely to be wrong."
```

- The depths are listed lightest first. Each path the change touches goes to
  the first depth whose `only` takes it, and the change gets the deepest of
  those, so a depth need not repeat the patterns of the lighter ones: above,
  a change to `docs/guide.md` and `src/lib.rs` is verified `full`, and one to
  `docs/guide.md` and `Cargo.lock` is verified `light`. A depth with an
  `only` never takes a change of no paths at all. The last depth may leave
  `only` out and then takes whatever is left. A change with a path no depth
  takes is asked for everything.
- `ask` is one line saying what a verifier does at that depth. `next` gives it
  to the verifier, and the comment a verdict writes repeats it. Where a depth
  has no `ask`, or the repository names no depths, `next` asks: "Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?"
- `verdict` works the depth out from the change and writes it into its record
  as `depth=<name>`. The verifier does not choose it.
- `mergelint/verdict-covers-head` accepts a passing verdict given at the depth
  the change is asked for or at one listed after it, and one that names no
  depth, which was asked for everything. A verdict given at a lighter depth
  does not cover the change, and neither does one naming a depth the file no
  longer has.
- `none` asks for no verdict: the change can merge on its checks. A verdict
  recorded all the same is read, and `FAIL` still stops the change. `none`
  comes first, has an `only` and has no `ask`.

A name is lowercase words joined by hyphens. A depth that could never apply,
such as one listed after a depth with no `only`, is refused when the file is
read.

The files the process stands on are verified at the deepest depth whatever
the `only` of a lighter one says. `mergelint.toml` is always one of them, and
a repository names more:

```toml
protect = [".github/workflows/**", "CODEOWNERS"]
```

A change that touches one of them is taken by no depth with an `only`: it
gets the last depth when that one leaves `only` out, and is asked for
everything when none does. So a depth such as `only = ["*.toml"]` lightens
`Cargo.toml` and never `mergelint.toml`, and `next` asks the verifier for the
deepest depth's `ask`. A pattern in `protect` may not be empty.

## A change that loosens the rules

A change judged by the rules on the default branch could still loosen them
for every change after it, and an agent that may land could land that too.
`mergelint/rules-not-loosened`, in `mergelint/recommended`, stops a change
whose own `mergelint.toml` loosens the default branch's:

```text
error  mergelint/rules-not-loosened  it loosens the rules every change is judged by: it turns mergelint/ci-passes from error to warn; that is a person's decision, so mergelint does not land it, and a person merges it on the forge
cannot merge
```

It is owed by nobody: `next` says to wait, and `land` refuses. A person reads
what it loosens and merges it on the forge, which is the path an account
acting for an agent is not meant to take.

A repository can name the people whose approval lets such a change land:

```toml
[rules]
"mergelint/rules-not-loosened" = ["error", { people = "alice, bob" }]
```

A pull request that loosens the rules then lands once one of them approves
it on the forge at its head: their latest review of it approves, and it is of
the head commit. An approval of an earlier commit counts for nothing, nor one
from an account not named or that may not write to the repository; a commit
without a pull request has no approvals. The finding names the people while
none has. They are read from the default branch's `mergelint.toml`, and
naming another one loosens the rules, so a name is added with the approval of
someone already named; taking one out loosens nothing.

An approval tells a person from an agent only when the agent cannot give it.
On GitHub the account that opened a pull request cannot approve it, and an
agent that holds a named person's account can approve anything else. So the
people are accounts no agent holds, and agents work through accounts of their
own; `mergelint doctor` warns when the account it reaches GitHub as is one of
the people. While agents use a person's own account, leave `people` out: the
person then merges such a change on the forge. An agent holding that account
could merge it there too, and only the forge's own protection, such as
requiring a person's review of changes to `mergelint.toml` from accounts that
may not bypass it, keeps one from doing so.

What counts as loosening, each named as above:

- a rule's level lowered, or the rule turned off, a preset left out of
  `extends` among them; a rule's option changed the way that lets more
  through: a limit such as `max_paths` raised, one below 0 counting as 0, a
  flag such as `scope` turned
  back to `true`, a name added to a list that lets changes through, such as
  `types` or `people`, or taken out of one that holds them, such as
  `labels`; what a declared rule judges changed;
- a check removed, or what it runs changed, or the paths it runs for given up
  (a pattern it no longer has, or patterns given to one that had none), or
  `reuse = "paths"` given to it;
- a depth removed; a depth with an `only` given a pattern it did not have,
  or none at all; what a depth asks changed; a depth added that is lighter
  than the deepest; the depths reordered;
- a pattern `protect` no longer has;
- an account added to `[records] writers`, the prefix changed, verdicts let
  build on earlier ones or carry across a rebase;
- the forge command or the oracle changed;
- `mergelint.toml` removed.

A pattern is compared as written, so one narrower than the one it replaces
counts too: mergelint cannot tell `docs/guides/**` from a wider pattern
without reading every path. Adding the first `mergelint.toml`, tightening a
rule or its options, adding a check or protecting more loosens nothing. An
option left out counts as its usual value, so `{ scope = false }` added to
`mergelint/conventional-title` tightens it, and taking it out again loosens
it. The change's own
`mergelint.toml` is read from the forge at its head, and only when the change
touches it; when it cannot be read, or does not read as rules, the change is
stopped as if it loosened them, since nobody can say it does not. `audit` does
not judge this rule: a change already landed has no default branch from
before it to compare with.

## Verifying again after a verdict

A change that was verified and then got new commits is, by default, verified
whole again. A repository can let the next verdict build on the last one:

```toml
[records]
reverify = "since-last-verdict"
```

- It applies when an earlier commit of the change carries a verdict that
  verified, `PASS`, `PASS+NOTES` or `FAIL`. A commit whose newest verdict is
  `cannot-run` or `not-run` is passed over, since that verified nothing, and
  so is a verdict whose own footing is not on record or is ten verdicts deep
  already. Of the commits that are left, the one whose verdict was written
  last is taken, and the forge is asked whether that commit lies behind the
  head. When it does not, because it was rebased away from under the
  verdict, nothing is built on: no older verdict is tried in its place. Nor
  is anything built on when three hundred files or more changed since that
  commit, which is as many as GitHub lists. An answer about it that cannot
  be read is an error, not a reason to verify the whole change.
- Nor is it built on when the rules in force would turn down a verdict built
  on it and take one about the whole change: the rules are asked about both
  before anything is offered. So with `pstack/author-not-verifier` on, the
  author's own verdict is not built on, and neither is a verdict when no
  verdict it would rest on was given at a depth that covers the change.
- `next` then asks the verifier to read that verdict and verify what changed
  since it, and how many commits that is. After a `FAIL` it asks as well
  whether what was found is put right. The depth asked is the depth of the
  paths that changed since, so a fix to the docs after a full verification is
  verified as a change to the docs.
- `verdict` writes `after=<that commit>` and the depth of what changed since,
  and says which it recorded: `recorded <verdict> at <sha> by <name>, about
  what changed since <commit>` or `…, about the whole change`, without
  ` by <name>` when no name is given. `--whole`
  records a verdict about the whole change all the same. When the forge does not answer what
  changed since that commit, `verdict` records nothing rather than a verdict
  about the whole change.
- On a pull request the earlier verdict is in the same thread. For a commit
  without one, the records on the commits it grew from since the default
  branch are read, each from the comments on its own commit and only when it
  is about that commit, and taken in the order they were written, as in a
  thread. That is done for a change of up to a hundred commits; a longer one
  builds on nothing, and `next` asks for the whole change without saying that
  this is why.
- `mergelint/verdict-covers-head` accepts a passing verdict that builds on
  earlier ones when every one of them is on record and verified, back to one
  that was about the whole change, and at least one of them was given at a
  depth that covers what the change asks for. Through at most ten.
- `pstack/author-not-verifier` looks at the verdicts the head's verdict builds
  on as well. When one of them is the author's, someone else verifies the
  whole change and records it with `--whole`.
- Without the setting a verdict that says `after=` does not cover the change.

What is built on is the earlier verifier's word, notes included. Whoever
verifies what changed since reads what was not tried then, and tries it or
says it is still not tried. mergelint cannot tell how much an earlier
verification looked at; it tells only that one is on record, where, and that
the head grew from there. Through a `[forge] command`, `next` and `verdict`
build on nothing: such a forge is not asked what changed since a commit.

## Carrying a verdict across a rebase

A record is about one commit. Rebasing a change gives it new commits, so the
verdict it had no longer covers its head, even when nothing about the change
itself is different. A repository can let such a verdict carry:

```toml
[records]
carry = "same-patch"
```

- `check <change>` looks for the commit the change was last verified at and
  replays that change on the base the head has now: a three-way merge by git,
  from the commit the verdict there says the change was based on. Only the
  verdict is asked that; a verdict that names no base cannot be replayed from,
  whatever another record says. When the replay gives exactly the files of the
  head commit, and only then, the `checks` record says `replaces=<that
  commit>`: this head is that change, nothing added, nothing taken away. One
  character of difference, an indentation included, and it is not said. What
  is compared is the commit, never the files on disk.
- With `carry = "same-patch"`, a verdict recorded at a commit the head
  replaces counts as recorded at the head, as long as the newest record about
  every check at the head passed and no record about one check has failed
  since. Every rule then sees it at the head: a `FAIL` carries as a
  `PASS` does, the depth it was given at still has to cover the change, the
  author's own verdict is still the author's own, and a verdict that builds on
  an earlier one still has to have that one on record. A head that replaces a
  commit that replaced another carries from that one too, through at most ten.
- On a pull request the earlier verdict is in its comments, so `check` finds
  the commit by itself. A commit without a pull request has its records in its
  own comments, so it has to be told: `mergelint check <change> --replaces
  <full hash of the head before the rebase>`. When that commit carries no
  verdict because it was itself recorded as replacing another, the one it
  replaces is followed until a verdict is found, and that commit is replayed
  and named in the record. The records of a commit named by `replaces=`, and
  where verdicts build on earlier ones those of the commits it grew from, are
  then read with the change, by `can-merge` and `audit` alike.
- Without `carry`, a record may still say `replaces=`, and nothing is carried.
- A change brought up to date by merging the default branch into it, rather
  than by rebasing, is replayed the same way: its head is then a merge
  commit, and the replay has to give exactly its files.

The replay is done by git as it comes, with nothing of this repository's or
this user's merge settings, merge drivers or attributes: a rebase that only
those made clean is not the same change to anyone else, and is not recorded as
one. It needs both commits and the bases they had in the checkout; they are
there, where the rebase was done. When they are not, when the change does not
apply cleanly, or when the forge does not say what the head is based on,
nothing is recorded as replaced. Asked with `--replaces`, `check` says why on
the line `not recorded as replacing <commit>: ...` and records the checks all
the same.

`can-merge` takes a `replaces=` it reads as written, as it takes every record
from an account that may write records; it does not replay the change again.
Carrying takes the verifier's word for the change and git's word that it is
the same change. It does not take anyone's word that the change still works on
its new base: that is what the checks at the new head are for. A check with
`reuse = "paths"` is the one exception: when the default branch brought
nothing under its paths, it is not run at the new head, and the repository's
word that it reads nothing outside them stands in for running it. Carrying and
`reuse = "paths"` together then leave nobody to run that check on the change
and the new base together, so its paths have to name every file it depends
on.

## What a command leaves behind when it records

`check <change>`, `verdict`, `submit` and `verify-start` each write one comment,
on the pull request or on the commit. After writing it, the command reads the change again
and does three things:

1. Prints `now: ...`: whether the change can merge with this record in place,
   and if not, the one next thing and who does it. It is judged as `can-merge`
   judges, the oracle included, and it says how many warnings there are.
2. Adds the same sentence to the comment it just wrote, under "Where this
   stands, as of this record", so a reader of the pull request sees it without
   running anything. This is the only time a comment is edited, and only by the
   command that wrote it a moment before; the records in it do not change.
3. On a pull request, folds away as outdated the earlier comments whose records
   are all about commits that are no longer the head. They stay readable and
   still count as history; they stop crowding the page. The comment that names
   the author is never folded.

The record is written first and stands whatever happens to these three. When
the forge does not show the new record yet, cannot be read again, or the rules
in `mergelint.toml` cannot be resolved, nothing is claimed about where the
change stands: there is no `now:` line, the comment stays as written, and a
line on standard error says why. With a forge given by `[forge] command`, only
the first is done.

## Reaching the forge

Commands that read or write a change reach it in the first of these ways that
applies:

1. The command under `[forge] command` in `mergelint.toml`, when there is one.
   See [forge-command.md](forge-command.md).
2. GitHub's API, directly, when `GITHUB_TOKEN` or `GH_TOKEN` is set and the
   repository is on github.com, or on another host whose API
   `GITHUB_API_URL` names. The repository is the one `GITHUB_REPOSITORY`
   names, or else the `origin` remote's. `GITHUB_GRAPHQL_URL` names the
   GraphQL address where it does not follow from `GITHUB_API_URL`
   (`https://<host>/api/graphql` for `https://<host>/api/v3`). With
   `GITHUB_REPOSITORY`, the host the repository is on is the one
   `GITHUB_SERVER_URL` names, github.com without it; a value that is not the
   address of a host, as `https://github.example.com` is, is refused. This is
   what runs in GitHub Actions with nothing installed.
3. The GitHub CLI, `gh`, installed and signed in to the repository's host.

So `gh` is needed only when there is no token, or when the repository is on
another host and `GITHUB_API_URL` is not set. Naming the repository from the
`origin` remote needs `git`; on a machine without `git`, set
`GITHUB_REPOSITORY`. `mergelint check` without a pull request, and
`mergelint rules`, reach nothing.

Judging, as `can-merge`, `next`, `audit` and `stats` do, only reads. In GitHub
Actions, `can-merge` and `next` judge a pull request with the job's token and
`contents`, `pull-requests`, `issues`, `checks` and `statuses` at `read`, as
`.github/workflows/mergelint.yml` in this repository has them. `check`,
`submit`, `verify-start` and `verdict` write comments, and `land` and `ready`
merge and mark pull requests, so they need a token that may write to the
repository. A record counts only when an account that may write to the
repository wrote it, or one named in `[records] writers`.

## Asking an oracle

A rule that asks a question is answered by the oracle `mergelint.toml` names:

```toml
[oracle]
use = "jev"
model = "jev-latest"
```

- `use` is the oracle. This build has one, `jev`: TypeSafe's Jev.
- `model` is the model asked, `jev-latest` when left out. Name a fixed one to
  keep the same judge for the same question.
- `url` replaces the service's address, for a proxy.

The key is read from the environment variable `TYPESAFE_API_KEY` and from
nowhere else. `mergelint.toml` has no place for it, and mergelint reads no
`.env` file: put the key in the environment with whatever already does that
for you (a shell profile, direnv, a secret manager's `run`, CI secrets).

Without the key, or when the oracle cannot be reached or answers unsurely,
the rule warns, says why, and stops nothing; every other rule is judged as
usual. With the key, the title and description the rule asks about are sent to
the oracle's service.

Rules that ask, each off until a repository turns it on:

- `pstack/description-says-why`: whether the description gives a reason the
  change is needed, beyond describing what was changed.
- `mergelint/one-behaviour`: whether the description describes a single
  change in behaviour, its tests and documentation counted as part of it,
  rather than several that could each stand alone. When the answer is no, it
  asks the author to split the change.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | done; for `can-merge`, the change can merge; for `check`, every check passed, or with `--only` none of those named is for the change; for `land`, the change is landed |
| `1` | the change cannot merge, and `land` landed nothing; for `check`, a check failed; for `verify-start`, another verifier has the head; for `ready`, something is still owed; for `stats --check`, a line of the budget is over; for `doctor`, something is to fix |
| `2` | the command line was not understood, a verdict that is not one of the five included |
| `3` | the command could not run: no `mergelint.toml`, a rule it names does not exist, the change could not be read or is a pull request closed or merged, the checkout is not clean or not at the head; for `land`, the head is not the one `--head` names, the branch it lands on is not at the commit `--onto` names, the head or that branch moved while the rules' commands ran or which commit the branch is at is not known, what the commands read kept changing while they ran, or the message given cannot be taken or the message command gave none |

A change that could not be judged is never reported as one that can merge.

## `mergelint stats [--limit <n>] [--json] [--compare <commit> | --check]`

Reads the last `n` changes that reached the default branch, 30 when left out
and 200 at most, as `audit` does, and says how they went. It judges nothing
and changes nothing.

```text
changes that reached the default branch: 30 (1 more could not be read)
failed verification before landing: 12 of 29
carried across a rebase: 2 of 29
reverts among them: 1
landed commits that failed CI: 1 of the 27 CI reported on
from the first checks to landing: median 15m, longest 1h43m, of 25
from the first checks to the passing verdict: median 11m, longest 1h40m, of 25
from the passing verdict to landing: median 1m, longest 2h05m, of 25
time the checks of a change took: median 4m, longest 31m, of 22
landed at the depth: full 9, light 8, standard 12
touched by a quarter of them or more:
  14  docs/commands.md
time the checks took, where it was recorded:
  test  41 runs, median 3m 10s, 90% under 6m 02s, slowest 9m 40s, 2h 11m 20s in all; failed 3 times, on 2 changes
  lint  41 runs, median 12s, 90% under 20s, slowest 31s, 8m 12s in all; never failed
never failed in 10 runs or more: lint; does what they catch earn the time they take?
verdicts that verified only what changed since an earlier one: 12 of 40
failed verification first:
  #14  2 FAIL of 3 verdicts, 1h03m to land  feat: add search
```

- A change failed verification before landing when any verdict on it, at its
  head or at a commit it grew from, is `FAIL`. A verdict that did not verify,
  `cannot-run` or `not-run`, is not counted.
- It was carried across a rebase when the checks at its head say `replaces=`.
- The times are taken from when the comments holding the records were
  written: from the first `checks` record to the `landed` record, split at the
  newest passing verdict at the head. A change merged without
  `mergelint land` has no `landed` record and ends where the forge says it
  was merged, as GitHub says for a pull request. A commit pushed without one
  has no such time and is left out of the two times that end at landing; its
  time to the passing verdict still counts. A change whose forge does not say
  when its comments were written is left out of all three. A median
  of an even number is the mean of the middle two.
- The depth is the one the newest passing verdict at the head names; `no depth
  named` counts those that name none. Where the repository lets verdicts carry,
  a verdict at a commit the head replaces counts at the head, as `can-merge`
  takes it.
- A file is listed when at least two of the changes and a quarter of them
  touch it, ten at most, the most touched first.
- The time of the checks comes from the `ms=` on the `checks` records about
  one check, which `check <change>` writes for each check it runs; a check not
  run again adds no run. A run that failed counts as failed, and the changes
  it failed on are counted once each. The checks that took longest in all come
  first. A check that has run ten times or more without failing once is named:
  a rule, or a check, that cannot show it is worth its cost is a candidate to
  make lighter or to remove.
- A verdict verified only what changed since an earlier one when it says
  `after=`; it is counted among all the verdicts that verified.
- A revert is a change whose title begins `Revert "`, as GitHub writes one, or
  `revert:` or `revert(`. A landed commit failed CI when the forge says the CI
  on the commit the change is in the default branch as failed; GitHub says it
  for every commit on the line, and a change with no CI there, or CI still
  running, is not counted either way.
- The time the checks of a change took is every `ms=` on its records about one
  check added up, every attempt included, so a change whose checks ran three
  times counts three runs.

With `--compare <commit>`, the changes read are split at the change that
landed as that commit, or whose head is that commit, given whole or by at
least seven of its hex digits, or at the change a reference such as `#14`
names; one that names more than one change is refused. That change is left out, and
the same measures are given for those that landed before it and after it:

```text
split at 4f0c2a1e9b7d: 12 changes landed before it, 9 changes after it
failed verification before landing: 5 of 12, then 1 of 9
from the first checks to landing: median 42m, then median 18m
...
reverts: 1, then 0
landed commits that failed CI: 0 of 12, then 1 of 9
checks that never failed in ten runs or more: 2, then 0
```

So a change to the process, a rule or a check made lighter, can be judged by
what came after it. A commit that is not among the changes read is an error;
`--limit` reads further back. With `--json`, `{"compared_at", "before",
"after"}`, each as `stats --json` gives one.

With `--check`, the changes read are weighed against the `[budget]` in
`mergelint.toml`:

```toml
[budget]
failed_first_percent = 40   # changes that failed verification first, in percent
to_land_minutes = 120       # median from the first checks to landing
check_minutes = 15          # median time the checks of a change took
reverts = 1
red_after_landing = 0       # landed commits whose CI failed
unproven_checks = 0         # checks that never failed in ten runs or more
```

```text
over  failed verification before landing: 66% (2 of 3), at most 40%
ok    reverts: 1, at most 1
1 over budget
```

Each line given is weighed, and only those; a measure with nothing to measure
it by, such as times no comment says, is `not known` and not over. A share is
weighed by its count, so 1 of 3 is over 33 percent, and a time to the second. The last
line is `within budget` or how many lines are over, and the exit code is `0`
or `1`, so a script or an agent's loop can stop on it. Without a `[budget]`
the exit code is `3`. `--check` and `--compare` do not go together.

With `--json`, the same as one object: `changes`, `unread`, `failed_first`,
`carried`; `spans` with `to_land`, `to_verdict`, `verdict_to_land` and
`checks`, each `{"median", "longest", "of"}` in seconds or `null`; `depths`
and `hotspots` as lists; and `rounds`, one entry for each change read, with
its `change`, `title`, `verdicts`, `fails`, `depth`, `carried` and its three
times in seconds or `null`;
`checks`, one entry for each check with a time recorded: `check`, `runs`,
`total_ms`, `median_ms`, `ninetieth_ms`, `slowest_ms`, `failed`,
`changes_failed` and `unproven`; `verdicts` and `built_on`; and `reverts`,
`red_after_landing` and `ci_known`. Each of `rounds` also gives `checks`, the
seconds its checks took, `revert`, `red_after_landing` (true, false or `null`)
and `landed_as`. With `--check --json`, `{"within_budget", "budget"}`, each
line of the budget with `what`, `spent`, `allowed` and `over`; `spent` and
`allowed` are `{"part", "whole"}` for the share that failed first and
`{"percent"}` for what it may be, `{"seconds"}` for a time, `{"count"}` for a
count, and `null` when not known.

In the text `stats` prints, times are given two ways; in JSON they are whole
seconds or milliseconds, as named. The line on each check's time and every
line of the budget keep their seconds, as `2h 11m 20s`. The median and
longest of the other times, from the first checks to landing, to the passing
verdict and from it to landing, and the time the checks of a change took, the
medians `--compare` gives, and each change's time to land in the list of
those that failed first, are in whole minutes, as `1h03m`, or in seconds
under a minute.

## `mergelint audit [--limit <n>]`

Run in a checkout that holds `mergelint.toml`. Judges the last `n` changes that
reached the repository's default branch, 30 when left out and 200 at most, by
the rules in force today.

```text
#412  would pass  feat: add search
4f0c2a9d81b3  would pass  fix: say which list (no pull request, 3 commits)
9a1e07c35d2f  stopped by mergelint/verdict-covers-head  docs: fix a link (no pull request)
#411  stopped by team/migration-needs-plan  fix: widen the id column
#410  not judged: #410 changes 900 files and GitHub listed 100; ...
landed changes judged by today's rules: 5; 2 would be stopped, 2 would pass, 1 could not be judged
   1  mergelint/verdict-covers-head
   1  team/migration-needs-plan
not judged by audit, which cannot tell them for a change already landed: mergelint/rules-not-loosened
```

One line per change, newest first, then the totals, then each rule with the
number of changes it would have stopped, most first. Last, when any is on,
come the rules `audit` does not judge, since what they read is not there for
a change already landed: `mergelint/rules-not-loosened`, which compares with
the default branch from before the change; `mergelint/up-to-date`, which
counts the commits the head lacks; and a rule whose command runs
`at = "land"`. They stop no change here. A change that had no pull
request is shown by the first twelve digits of its last commit. It changes
nothing and writes nothing. The exit code is `0` whatever it finds.

The list is the default branch itself, walked back from its newest commit, so
whatever lies on the way is in it once and in the order it landed:

- A commit that a merged pull request of this repository brought in is that
  pull request, judged at the head it was merged with. It brought the commit
  in when it was merged into the default branch, or when the commit is the
  pull request's own merge commit, as after a release branch was merged into
  and the default branch then moved to it. A pull request that landed as
  several commits is listed once. One that merely holds a commit did not
  bring it in: a commit pushed to the default branch and later carried into
  another branch by a pull request is listed as the push it was.
- A commit whose newest `verdict` record names `since=` is the last commit of a
  change that had no pull request: everything after the commit named, up to
  it, judged as `can-merge` judged it before it landed. The walk goes on at
  the commit named. Without a verdict at the commit its newest `checks` record
  says it. A `since=` naming a commit that does not lie behind the one
  recorded is not believed. Where the repository lets a verdict build on an
  earlier one, the records on those commits are read with it, as `can-merge`
  reads them, so a verdict that builds on one at an earlier commit of the
  change is followed there too.
- Any other commit is a change of its own, judged alone from the files it
  changes itself. One pushed with no records is listed, and stopped by the
  rules that ask for records.

From one commit the walk goes to its first parent, so what a merge commit
brought in from the side is part of that merge and is not listed again.

What it cannot tell:

- Where the default branch stood between two pushes. A change recorded as
  running since a commit is judged as one, even when part of it was pushed
  ahead of the rest.
- What a record without `since=` reached over. It is about its commit alone,
  and the commits beneath it are listed on their own.
- A pull request the forge no longer shows, such as one opened from an account
  that is gone. Its commit is listed as having had none.
- A pull request merged as several commits while the default branch had
  another name. The forge still names the old branch as its base, so only the
  commit it calls the merge is taken for the pull request.

It answers "what would these rules have caught", which is how to choose rules
before turning them on. Rules that ask for records stop every change that
landed before the repository wrote records; that says the records were not
there, not that the changes were bad. With an oracle configured, rules that ask
a question are asked for every change listed.

## `mergelint can-merge <change> [--json] [--at land]`

Run in a directory that holds `mergelint.toml`.

Prints one line per finding, then one last line that is `can merge` or
`cannot merge`:

```text
error  mergelint/checks-pass-at-head  no checks were recorded at head 4f0c...
error  mergelint/verdict-covers-head  no verdict was recorded at head 4f0c...
warn   mergelint/records-hold-together  sha is missing in the record "mergelint-verdict verdict=PASS"
cannot merge
```

`can merge` means every rule the repository turned on found nothing that
stops the merge. It is as strong as those rules and the records they read:
mergelint did not run the tests, and a `checks` record is what its writer says
happened.

An `error` stops the merge. A `warn` is shown and does not.

With `--at land`, the change is judged as `land` would judge it just before
merging: the rules whose commands run `at = "land"` run too, where otherwise
they warn `not judged here`. Nothing is merged or written. Where a rule's
command judges the change and the forge does not say which commit the
branch it lands on is at, it refuses as `land` does, before any command
runs, and the exit code is `3`.

With `--json`, the same answer is one JSON object, for a program to read
instead of the lines; the exit code is the same:

```json
{
  "can_merge": false,
  "head": "4f0c...",
  "onto": "91be...",
  "records": {
    "checks": [
      {
        "kind": "checks",
        "sha": "4f0c...",
        "passed": true,
        "by": "octo",
        "account": "octo",
        "comment": "IC_kwDO...",
        "check": null,
        "depth": null,
        "since": "91be...",
        "after": null,
        "replaces": null,
        "ms": 81234,
        "fields": {
          "ms": "81234",
          "result": "pass",
          "sha": "4f0c...",
          "since": "91be..."
        }
      }
    ],
    "verdict": null,
    "replaces": [],
    "started": []
  },
  "verify": { "depth": null, "ask": null, "since": null },
  "findings": [
    {
      "rule": "mergelint/verdict-covers-head",
      "level": "error",
      "message": "no verdict was recorded at head 4f0c...",
      "owed_by": "verifier",
      "action": "verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict <change> <verdict> --by <your name> --head 4f0c...`",
      "held_by": null
    }
  ]
}
```

`onto` is the commit the branch the change lands on was at when it was
read, `null` when the forge does not say. `level` is `error` or `warn`;
`owed_by` is `author`, `verifier` or `nobody`;
`action` is the one thing that answers a finding owed by the author or a
verifier, and `null` for one owed by nobody, which only waiting or a person
answers; `held_by` names the verifier who has started on the head, or is
`null`. When the command cannot run, it prints no JSON: the reason goes to
standard error and the exit code is `3`, as without `--json`.

`records` are the records the rules read, so that a program need
not read the comments again:

- `checks`: at the head, the newest record about every check, and the newest
  about each check recorded on its own, oldest first.
- `verdict`: the newest verdict that counts at the head, or `null`. Where
  verdicts carry, it can be one written at a commit the head replaces; its
  `sha` is the commit it was written at.
- `replaces`: the commits the head replaces, by `replaces=`, newest first, as
  far as their records were read with the change.
- `started`: the `verify-start` records at the head, oldest first.

`verify` says how the change is to be verified: `depth`, the name of the
depth `[[verify]]` asks for, `none` when it asks for no verdict, or `null`
when no depth takes the change and everything is asked for; `ask`, that
depth's `ask`, or `null` when it has none; and `since`, where the
repository lets a verdict build on an earlier one and the change has one
worth building on, `after`, the commit of that verdict, `commits`, how many
came since, and the `depth` and `ask` for what changed since, or `null`.

Each record gives its `kind`, the `sha` it is about, `passed` for checks,
`verdict` for a verdict, `from` for a start and `as` for a landing; `by`, the
agent it names, or the account that wrote it when it names none; `account`,
that account; `comment`, the forge's id of the comment it is in; and what it
says of `check`, `depth`, `since`, `after`, `replaces` and `ms`, `null` when
it says nothing. `fields` holds every `key=value` of its line as written,
keys mergelint does not know included, such as `evidence=`, and a value in
quotes without them, its `\"` and `\\` read as `"` and `\`: a tool that
writes records of its own reads its keys back there.

The CI checks the forge reports for the head are read with the change.
`mergelint/ci-passes` requires all of them to have passed; it is off unless
the repository turns it on, because CI is not required. It is the one piece of
evidence here that does not rest on what a record's writer says.

Whether there is CI at all is the repository's choice. One that turns
`ci-passes` on asks for CI on every change: a head the forge reports no CI
checks for waits, and mergelint cannot tell CI that has not started yet from
CI that will never run. Where workflows leave some changes out, for instance
by the paths they touch, give the repository one job that runs for every
change and reports, so that every head has at least one check to wait for.

Three rules read how a pull request is proposed, and are off unless the
repository turns them on:

- `mergelint/not-draft` stops a pull request still marked as a draft. Its
  finding comes after the rest: while the author or a verifier still owes
  something, `next` names that first, and only then `mergelint ready`, before
  any wait such as CI that has not run, since some CI runs only once a pull
  request is ready.
- `mergelint/not-held` stops a change carrying a label that holds it: `hold`,
  or the labels `labels = "hold,rebasing"` names, joined by commas, in any
  case, as GitHub takes label names; a `labels` that names none leaves
  `hold`. It is owed by nobody here: whoever put
  the label on takes it off.
- `mergelint/targets-default-branch` stops a pull request that merges into
  another branch than the default one, such as one stacked on another.

GitHub gives the draft, the labels and both branches with the pull request; a
pull request with more labels than GitHub lists at once is not judged. A
commit without a pull request is no draft, has no labels and merges into the
default branch.

`mergelint/conventional-title`, off unless the repository turns it on, asks
for a title written as Conventional Commits writes one: a type, a scope in
parentheses if there is one, `!` when the change breaks something, then `: `
and a summary, as in `fix(list): stop the flicker`. The type is one of
`feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`,
`chore` and `revert`, or of those `types = "feat, fix, docs"` names, joined
by commas, in any case; a `types` that names none leaves the usual ones.
`scope = false` refuses a scope and `breaking = false` refuses the `!`, for a
repository whose titles are only `type: summary`. A commit without a pull
request is titled by the first line of its message as GitHub gives it, cut
at about seventy characters, which leaves a type and scope of the usual
length whole.

`mergelint/small-change`, off unless the repository turns it on, stops a
change that touches more than 30 paths, or than `max_paths = 12` says. A
file moved counts under both its names, as everywhere paths are matched. Its
finding asks the author to split the change.

`mergelint/up-to-date`, off unless the repository turns it on, stops a change
whose head lacks commits of the default branch, or more of them than
`behind_at_most = 3` allows; a negative one allows none. Its checks then ran
without what landed since, and two changes that each pass alone can fail
together. It counts commits, not what they bring: a head that lacks only
the merges of changes it is stacked on lacks them too. The finding asks the
author to bring the default branch in and check again; where verdicts carry
across a rebase, the verdict comes along. How far behind the head is is asked
of the forge only while this rule is on: GitHub compares the default branch
with the head, and a `[forge] command` gives it as `"behind"`. When it cannot
be told, the rule says so and stops the change. `audit` does not judge it: a
change already landed is not compared with what landed after it, and a
`"behind"` a forge command gives with one is not read.

A change whose files are listed only in part is not
judged: a rule limited to some paths could be skipped without anyone knowing.

### Rules that read the lines a change adds and removes

Whether code is right is for the checks. What a change does to them is not:
a check passes as well once a test it ran is skipped. A rule that reads the
lines a change adds and removes has them asked of the forge only while it is
on: GitHub gives them file by file, and a `[forge] command` as `"lines"`.

`mergelint/tests-not-skipped`, off unless the repository turns it on, stops a
change that adds a line keeping a test from running, in the languages it
knows, by what the line begins with:

| Files | Lines |
| --- | --- |
| `.rs` | `#[ignore` |
| `.js`, `.jsx`, `.ts`, `.tsx`, `.mjs`, `.cjs`, `.mts`, `.cts` | `it`, `test`, `describe`, `context` or `suite` with `.skip` or `.only`; `xit`, `xtest`, `xdescribe`, `xcontext`, `fit`, `fdescribe`, `fcontext` |
| `.py` | `@pytest.mark.skip` and `@unittest.skip`, with or without arguments; `pytest.skip(`, `self.skipTest(` |
| `.go` | `t.Skip`, `b.Skip`, `f.Skip` |
| `.swift` | `@Test` or `@Suite` with the trait `.disabled` on the same line, outside a quoted name; `throw XCTSkip(` |

A line counts whatever spaces come before it, and nowhere else: one that
quotes such a line, or comments it out, does not. A skip that carries its own
condition, such as `@pytest.mark.skipif`, `@unittest.skipIf` and
`@unittest.skipUnless` in Python, `.skipIf` and `.runIf` in the scripts, and
`.disabled(if:`, `.disabled { ... }`, `.enabled(if:`, `XCTSkipIf` and
`XCTSkipUnless` in Swift, is not counted when the condition begins on the
same line: the condition says where the test applies, such as on one system
or one version only, and the test still runs everywhere else. A line the
change also removes, as when a skipped test moves or is indented anew, is
not counted. A focused test counts, since
it leaves the rest out. Skipping a test is a person's decision, so the change
is landed by a person on the forge, or, with `people = "alice, bob"`, by
mergelint once one of them approves it at its head, read as the approvals of
`mergelint/rules-not-loosened` are. Its finding is owed by nobody, as that
rule's is, so `next` says to wait and `land` refuses; the finding ends by
saying what the author takes out if the line was not meant:

```text
error  mergelint/tests-not-skipped  the change keeps tests from running: tests/test_list.py adds `@unittest.skip("later")`; skipping a test is a person's decision, so mergelint does not land the change, and a person merges it on the forge; if that was not meant, take out what keeps them from running
```

A file in one of these languages whose
lines the forge left out, such as one too large for GitHub to show, stops the
change the same way, since nobody can say it skips nothing; so do lines that
could not be read at all. While one is left out, the lines read are not
judged on their own, since a skip in them may have moved from it. `audit`
judges it too: while it is on, the lines of each change `audit` lists are
asked of the forge, a request or more a change.

`mergelint/tests-not-removed`, off unless the repository turns it on, stops a
change that takes away more tests than it adds, counting the lines that
begin a test: `#[test]` or `#[tokio::test` in `.rs`, `def test` or
`async def test` in `.py`, `func Test` in `.go`, `@Test` or `func test` in
`.swift`, and `it(` or `test(` in the
scripts above, with any chain of `.each`, `.concurrent`, `.sequential` and
`.for` between the name and the call. In the scripts, what keeps a test or
the others from running is in the call itself, so a chain with anything else,
such as `.skip`, `.only`, `.todo`, `.skipIf` or `.runIf`, is not counted,
nor are `xit(`, `xtest(` and `fit(`, a `describe` or a hook: turning a test
into one of them takes a test away. `.fails` and `.failing` turn a test's
failure into a pass, so they are not counted either: turning a test into
one takes it away, and deleting one takes nothing away. Options given in the
call are not read, so `test("x", { skip: true }, ...)` counts as a test; a
type argument ends the chain, so `test.each<T>(` does not count. Tests are counted in every file of those languages, test
files or not, so `func TestMain` counts, and Go's benchmarks, fuzz tests and
examples do not. In Swift, a test written as `@Test` on the line above
`func testShows()` counts twice, as two lines that begin one, whether it is
taken away or added; renaming one so that its name no longer begins with
`test`, under an `@Test` line the change leaves alone, takes a test away, as
it does in XCTest. A test moved from one file to another, or renamed, takes
nothing away. In Rust, Python, Go and Swift a test skipped is still there, for
`mergelint/tests-not-skipped` to find. Its `people`, lines left out and
`audit` are as for `mergelint/tests-not-skipped`: while a file's lines are
left out, no count is made, since a test may have moved there.

`mergelint/lints-not-silenced`, off unless the repository turns it on, stops
a change that adds a line silencing a linter or a type checker: one that
begins with `#[allow(`, `#![allow(`, `#[expect(` or `#![expect(` in `.rs`; a
comment, from `#` on, with `noqa`, `type: ignore`, `pylint: disable` or
`pyright: ignore`, with or without the space, in `.py`; `//nolint` in `.go`; a comment, from `//` or
`/*` on, with `eslint-disable`, `@ts-ignore`, `@ts-expect-error`,
`@ts-nocheck`, `biome-ignore` or `oxlint-disable` in the scripts above; a
comment, from `//` or `/*` on, with `swiftlint:disable` in `.swift`. A
comment is found from where its mark first appears on the line, so one
inside a string can be taken for a comment. As for
`mergelint/tests-not-skipped`, a line the change also removes is not counted,
and `people`, lines left out and `audit` work the same way.

## `mergelint check`

Run at the root of a checkout, where `mergelint.toml` is. Runs every
`[checks.<name>]` command on the checkout as it is, uncommitted work included,
and records nothing. It needs no change on a forge and no GitHub CLI. This is the
one to run while working.

The last line is `checks passed; nothing was recorded` or
`checks failed: <names>; nothing was recorded`.

A check that names paths runs only when the work here touches one of them:
the files any commit since `HEAD` left the default branch
(`refs/remotes/origin/HEAD`) touched, merges and submodules included, under
both names when moved, the files changed and not committed (one whose time
alone changed counts too, since git is not asked to look again), and the files
git neither tracks nor ignores. They are read with git's commands for scripts,
which its settings for showing logs and diffs, such as `diff.relative`,
`log.diffMerges`, `log.showSignature` or which submodules to ignore, do not
change. A check for other paths is not run, and `check` says so as
`check <change>` does. When git does not say where the default branch is, or
cannot list the paths, every check runs, and standard error says that the
checks that name paths ran too. A stale `origin/HEAD` only makes the work look larger, so more
checks run, not fewer. A file git was told to overlook is not among the
paths; `check <change>` reads the paths from the forge in any case.

### Checks that already passed are not run again

A check that passed is remembered for the exact set of files it ran on: the
tree git would write for the checkout as it is, uncommitted and untracked files
included. Running `check` again on the same files, with the same command, skips
it and says so:

```text
not run again, passed earlier on exactly these files: lint, test (--fresh runs them)
checks passed; nothing was recorded
```

Committing those files does not change the tree, so `check <change>`
after a passing `check` records the pass without running anything. A failure
is never remembered. `--fresh` runs everything.

A check that names paths can be remembered for the files under them alone:

```toml
[checks.screens]
run = "pnpm screens"
when = { paths = ["ui/**", "package.json", "pnpm-lock.yaml"] }
reuse = "paths"
```

Its pass then holds while every file its paths match is exactly as it was,
whatever changed elsewhere, so a rebase onto a default branch that brought
nothing under those paths does not run it again:

```text
not run again, passed earlier on exactly these files under their paths: screens (--fresh runs them)
```

It is the repository's word that the check reads nothing outside its paths;
name every file it depends on, the lockfile and the tool's settings too. Where
verdicts carry across a rebase, nothing else tries the change on its new base
for that check; see "Carrying a verdict across a rebase".
`reuse = "paths"` without `when.paths`, or `reuse` with another value, is
refused. When git cannot list the files under the paths, the check is
remembered for the whole tree, as one without `reuse`.

Two runs on exactly the same files do not both run a check. The second waits
for the first and, when that passed, takes its pass; when it failed, runs the
check itself. `--fresh` waits for nobody.

The files are the ones that are there: a file git was told to overlook with
`assume-unchanged` or `skip-worktree` is named as it is, and so is a file put
where a sparse checkout leaves one out. A pass made while such a file differed
from the commit is not a pass for the commit; one that holds what the commit
holds changes nothing.

What is remembered lives under the repository's `.git/mergelint/`, shared by
its worktrees, never committed. It knows the files and the command and nothing
else: after changing a tool, a dependency outside the repository or the
environment, use `--fresh`.

While it runs, a command keeps copies of git's index under
`.git/mergelint/scratch/` and removes them when it is done. What a run that was
stopped midway left there is removed by the next run.

Remembering needs git 2.34 or newer. With an older git nothing is remembered
and every check runs every time, and `check` says so on standard error, with
what git said.

## `mergelint check <change>`

Run at the root of a checkout of the change's head, where
`mergelint.toml` is. This is the one to run once the work is pushed.

1. Refuses, running nothing, when the checkout has changes that are not
   committed, or when its commit is not the change's head. Files git does not
   track yet count, whatever git is set to show. So does any change to a file
   git was told to overlook with `assume-unchanged` or `skip-worktree`, or
   assumes unchanged because `core.ignoreStat` is set: its content, its mode,
   what a link points at, or its being gone. Such a file is compared by what
   it holds, never by its size and time. One thing is not a change: a
   `skip-worktree` file that is not in the checkout at all, as in a sparse
   checkout; a file put there is compared with the commit like any other. A
   record names a commit; the checks must have run on exactly that commit.
   It refuses, too, a pull request opened by an account that may not write to
   the repository: its checks are the commands it brings, and they would run
   with whatever the machine holds, its tokens and keys among them. Whether to
   run them, there or somewhere that holds nothing, is a person's decision;
   `--outside` runs them once a person has made it.
2. Runs every `[checks.<name>]` command with `sh`, in order, without input.
   One failing does not stop the rest. A check that names paths,
   `when = { paths = ["ui/**"] }`, runs only when the change touches one of
   them; for any other change it is not run, and the comment says so. When no
   check concerns the change, nothing runs and the record says `result=pass`:
   every check the repository asks of these paths passed.
3. Writes one comment on the pull request or the commit. It holds the
   records out of sight: one line for each check, `check=<name>`, with how
   long it took (`ms=`), or none when it was not run again, then
   `mergelint-checks sha=<head> result=pass` or `result=fail` about every
   check, with how long those that ran took together. That last line is the
   newest, and it is the one that says how the run as a whole went. For readers it says which
   checks ran, with which commands, on which commit, how each went and how
   long it took. The output of a failed check is not posted.

With `--only <names>`, the checks named, joined by commas, are the only ones
run, for a machine that runs those: a Linux machine `--only rust`, a Mac
`--only mac-ui`. Each is recorded on its own line, `check=<name>`, and the
comment names only them. A name `mergelint.toml` does not declare is refused,
and when none of those named is for the paths the change touches, nothing is
run or recorded and the exit code is `0`: there is nothing for that machine to
do on this change, and nothing is owed.

```text
not run, not for the paths this change touches: mac-ui
nothing to run here; nothing was recorded
```

`mergelint/checks-pass-at-head` then asks that every check
the change needs, those whose paths it touches, passed at the head, by the
newest record about it: one with its name or one about every check. It names
the checks still missing or failed, and the `--only` that records them. Plain
`mergelint check --only <names>` runs only those too, and records nothing. A
run with `--only` is never recorded as replacing an earlier commit, and
`--replaces` with `--only` is refused: a verdict carries across a rebase on a
record of every check.

With `--by <name>`, the same comment also records that the author of the change
is the agent of that name, as `mergelint submit` would. Agents that share an
account use it, so the author's side is one comment for each commit.

With `--replaces <commit>`, `check` tests whether this head is exactly the
change at that earlier commit, replayed on a new base, and says so in the
record when it is. It takes a full hash. Where the repository lets verdicts
carry, it looks for such a commit by itself as well. See "Carrying a verdict
across a rebase".

Prints `ran and passed: <names>` for the checks that passed, and what they
printed only with `--show`, and `not run, not for the paths this change
touches: <names>` for the checks that name other paths. For one that failed, prints its name,
its command and its output. The last line is `checks passed at <sha>; recorded`
or `checks failed at <sha>: <names>; recorded`.

The record is written as the account the token or the GitHub CLI belongs to.
Nothing proves that a `checks` record was written by this command rather than
by hand; `mergelint/ci-passes` is the evidence that does not depend on that.

## `mergelint land <change> [--by <name>] [--message-file <file> \| --message-command <command>] [--head <commit>] [--onto <commit>]`

Run in a directory that holds `mergelint.toml`. Judges the change exactly as
`can-merge` does and, only when it can merge, lands it.

```text
warn   mergelint/records-hold-together  sha is missing in the record "mergelint-verdict verdict=PASS"
landed 4f0c... as 91be...; recorded
```

A warning does not stop a landing. The warnings the change was landed with are
printed above the last line, as `can-merge` prints them, and counted in the
comment it writes.

`--head <commit>` names, by its full hash, the head the caller checked and
had verified. When the change's head is another, nothing is judged or
landed, and the exit code is `3`:

```text
mergelint: the change's head is 4f0c..., not 9a1b..., which --head names; nothing was landed, since the head that was checked and verified is not the one that would land
```

Without it, `land` lands the head it reads, as long as that head can merge.

`--onto <commit>` names, by its full hash, the commit the branch the change
lands on was at when the caller checked the change merged onto it, as
`can-merge --json` gives it under `onto`. When that branch is at another,
or the forge does not say where it is, nothing is judged or landed, and the
exit code is `3`:

```text
mergelint: main is at 77d2..., not 91be..., which --onto names; nothing was landed, since the change was checked onto another commit than the one it would land on
```

The forge merges a pull request onto the branch as it is when it merges, and
nothing holds the branch still in between: `--onto`, and the second reading
below where a rule's command judges the change, narrow that gap to the time
between the last reading and the merge. Where no rule's command judges the
change, the last reading is the first; a `--message-command` runs after the
last one, so the time it takes is in the gap too. A branch protection that
requires branches to be up to date before merging closes it, unless the
account that lands may bypass it. A merge queue does not: GitHub's merge
endpoint, which `land` merges a pull request through, does not merge through
one, and a queue runs the forge's checks on the change merged, not the rules'
commands. A commit without a pull request has no such gap, since the default
branch is never forced to it, as below.

A rule whose command runs `at = "land"` is judged here, and by `can-merge
--at land`, and nowhere else: `can-merge` without `--at land` and `next`
show it as `not judged here`, and `land` runs it before it merges, so a
change that can merge there may still be refused here. See
[rule-command.md](rule-command.md).

A rule's command can take minutes, and the change can change meanwhile. So
when the rules' commands ran and found nothing that stops the change, `land`
reads it again before it merges. When its head has moved, nothing is landed
and the exit code is `3`. So too when the branch it lands on moved, the one a
pull request merges into or the default branch for a commit: a command that
built the change merged built it onto that branch as it was, and the forge
would merge it onto the one there is now. Run `land` again to have the
commands judge that one. What is compared is the commit the branch is at,
`onto`, which the forge reads with the change: GitHub reads it, and a
`[forge] command` gives it as `"onto"`. When the forge does not say it, no
command runs and nothing lands, and when it says it before the commands and
not after, nothing lands either, since nobody can say the branch held
still; both are exit code `3`. Otherwise the change is judged again as it
is then, and a question asked again only when what it asks about changed. A
`FAIL` recorded, a label that holds it put on, or anything else that stops
it meanwhile then stops it, and the records it lands with, as trailers, are
those it has then. The commands' answers are kept when what they read, the
JSON in [rule-command.md](rule-command.md), is as it was. When it changed,
its description, labels, records or CI for instance, the commands run once
more on the change as it is then, and `land` reads it once more after them;
when it changed again by then, nothing lands and the exit code is `3`, naming
what changed. Run `land` again once the change holds still.

- **A pull request** is merged through the forge at the head that was judged.
  When the head has moved since, the forge refuses and nothing is merged.
  `[land] method` in `mergelint.toml` is `merge`, `squash` or `rebase`; left
  out, the forge's own default is used.
  `[land] message` says what the commit that lands says. Left out, the forge
  writes it. `records` puts the records the change was judged by, those
  `can-merge --json` gives, as trailers in its message, one per record:

  ```text
  Mergelint-Record: mergelint-checks sha=4f0c... result=pass by=worker
  Mergelint-Record: mergelint-verdict sha=4f0c... verdict=PASS by=verifier depth=full
  ```

  `pull-request` makes its title the pull request's title, which GitHub
  follows with its number, and its message the description followed by those
  trailers; a description that ends in trailers of its own, such as
  `Co-authored-by:`, folded lines and Windows line endings included, gets them
  added to that block so that git still reads them. Either applies when the
  pull request is merged or squashed; with `rebase` no commit of its own is
  made, so neither is sent.

  `--message-file <file>` gives the message instead, whatever `[land]
  message` says, for a repository whose own tools write it. The file's first
  line is the title, as it is, with no number added; the rest, after any
  blank lines, is the message, and the records follow it as trailers, joined
  to a trailer block it ends in, as with `pull-request`:

  ```text
  fix: stop the flicker

  It flickered.

  Team-Scope: list
  Mergelint-Record: mergelint-checks sha=4f0c... result=pass by=worker
  Mergelint-Record: mergelint-verdict sha=4f0c... verdict=PASS by=verifier depth=full
  ```

  Windows line endings in the file read as plain newlines. A file that
  cannot be read, or whose first line is empty, is refused, and so is the
  flag where `[land] method` is `rebase` or the change is named by a
  commit's hash on GitHub, which lands as it is; then nothing is judged or
  landed.

  `--message-command <command>` has a command of the repository's own write
  the message instead, once `land` has judged the change for the last time,
  just before it merges. A message written before `land` runs can say
  something a record written meanwhile contradicts, such as a verdict; one
  the command writes is about the change as it lands. The command runs
  through `sh` in the directory `land` runs in. It reads the change on
  standard input as the JSON a rule's command reads, described in
  [rule-command.md](rule-command.md), without `rule` and with `trailers`, the
  `Mergelint-Record:` lines `land` adds after the message. It prints the
  message as the file holds it, the title on its first line; the records
  follow it as they follow the file's. A command that does not start, is
  stopped by a signal, exits with a code other than `0`, or prints something
  that is not text or has no title lands nothing, and the exit code is `3`. It is
  refused where `--message-file` is, and giving both is a usage error. Keep it
  to writing text from what it reads: the forge merges onto the branch as it
  is when the command is done.
- **A commit without a pull request** lands by moving the default branch
  forward to exactly that commit, which keeps its own message. It is never
  forced: when the default branch has moved so that the commit is no longer
  ahead of it, the forge refuses, and the change has to be rebased and
  verified again.
- **A change that cannot merge** is not landed. The findings are printed as by
  `can-merge`, then `nothing was landed`, and the exit code is `1`.
- **A change in another repository** is not landed: a pull request or commit
  named by a URL has to be on the host and in the repository `land` is run
  in, and is refused before it is read or judged otherwise. The rules that
  judge a change are the ones in the `mergelint.toml` on this repository's
  default branch, or in the directory's until the default branch has one, and
  they are that repository's to state. When mergelint cannot tell which
  repository this is, nothing is landed. Through a forge given by a command,
  which repository a reference is in is the command's to know.
- **A commit that is the head of a pull request**, named by its hash, is
  judged as that pull request and landed as a commit: the default branch
  moves forward to it, `[land] method` is not used, and the record goes on the
  commit. The forge then shows the pull request as merged. Name the pull
  request to have it merged as one.

After landing it writes one comment on the change with the record
`mergelint-landed sha=<head> as=<commit>`, with `by=<name>` when given: the
commit the change was judged at, and the commit it is in its base branch as.
When that comment cannot be written the change is landed all the same; the
last line then lacks `; recorded` and standard error says why.

Anything else is exit code `3`, and nothing is landed: the rules could not
be resolved, the change could not be read, the forge refused, the head is
not the one `--head` names, the branch it lands on is not at the commit
`--onto` names, the head or that branch moved while the rules' commands ran
or which commit the branch is at is not known, what the commands read kept
changing while they ran, or the message given cannot be taken or the message
command gave none. When GitHub
refuses the merge, or its answer is lost, as a timeout loses it, `land` reads
back whether the change is in. A pull request merged at the head that was
judged, or a default branch now at that commit, counts as landed and is
recorded as one. If the change is not in, the message says where it stands;
if even that cannot be read, it says the change may be landed: look before
landing it again. When the forge, GitHub or a command, does not say which
commit the change landed as, it may be in, nothing is recorded on it, and the
message says so. `land` needs an account that may merge, or push to the
default branch, as the repository's own protections allow; mergelint asks
for no more than the forge gives.

## `mergelint ready <change>`

Marks a draft pull request ready for review, at the head it judged, once
nothing the author or a verifier owes stops it:

```text
marked ready for review at 4f0c...
```

It judges the change as `can-merge` does, by the same rules, and counts every
error owed by the author or a verifier other than the draft itself. A wait
owed by nobody, such as CI that has not run or a label that holds the change,
does not keep it a draft. When something is owed, the findings are printed,
then `not marked ready: something above is still owed`, and the exit code is
`1`. A change that is not a draft is left as it is: `it is not a draft;
nothing was changed`. When the head has moved since it was judged, nothing is
marked. A change in another repository is refused, as by `land`. Nothing is
recorded.

## `mergelint doctor`

Says, one line each, what is set up where it is run and what is not, and
changes nothing:

```text
ok       git 2.47
ok       refs/remotes/origin/HEAD names the default branch
ok       mergelint.toml: 5 rules on, 2 checks
ok       GitHub is reached through the GitHub CLI, for acme/widgets
ok       the default branch's mergelint.toml is read, and judges every change
problem  you may only read acme/widgets; records written from here do not count, and nothing lands
1 problem to fix
```

It looks at:

- git, and whether it is new enough to remember passes (2.34);
- whether `refs/remotes/origin/HEAD` names the default branch, without which
  `mergelint check` runs every check;
- `mergelint.toml` here: that it reads, how many rules it turns on and how
  many checks it declares, and that the program each check and each rule's
  command starts is found, read past variables set before it and quotes
  around it; a command written with the shell's own syntax, such as
  `(cd ui && pnpm test)`, is not looked into;
- the oracle: one this build does not have is a problem, and a missing
  `TYPESAFE_API_KEY` a warning, since rules that ask a question then warn
  instead of being judged;
- the forge: how GitHub is reached, with a token or through the GitHub CLI,
  which repository this is, whether the default branch's `mergelint.toml`
  reads, and whether you may write to the repository, which recording and
  landing need; a warning, naming the rule, when the account GitHub is
  reached as is one of the `people` of a rule that is on, or one a declared
  rule that is on requires `approval` from, since an agent running
  mergelint with it can approve as a person. Through a `[forge] command`,
  only the rules are read, with a warning when that command is the one the
  `mergelint.toml` here names because git shows none on the default branch.

A line that begins `warn` is worth knowing and fixes nothing that stops
mergelint working. The last line is `nothing to fix` or how many problems
there are, and the exit code is `0` or `1`.

## `mergelint update [--check]`

Installs the newest release of mergelint from GitHub in place of the one that
runs:

```text
updated mergelint 0.1.0 to 0.2.0 at /Users/octo/.local/bin/mergelint
the skill for agents changes with it: `mergelint skill` prints the one for 0.2.0
```

It reads the newest release of `mergelint/mergelint`, or of the repository
`MERGELINT_RELEASES` names, with the token in `GITHUB_TOKEN` or `GH_TOKEN`.
Without one it reads the release as anyone may read a public repository's,
and when that fails, as for a private one, through the GitHub CLI; when both
fail, it says what each answered. A release holds
one binary for each machine it is built for, named `mergelint-<target>`
(`aarch64-apple-darwin`, `x86_64-apple-darwin`, `aarch64-unknown-linux-musl`,
`x86_64-unknown-linux-musl`), and `SHA256SUMS`. It downloads the one for this
machine and installs it only when:

- its SHA-256 is the one `SHA256SUMS` gives for it;
- it runs, and says it is the version of the release.

It is written next to the running binary and then put in its place, so a
failure at any step leaves the running one as it was, and says why. A release
no newer than this one changes nothing: `mergelint 0.2.0 is the newest
release`. With `--check`, it only says whether there is a newer one. It needs
to be allowed to write where mergelint is installed.

## `mergelint skill`

Prints the skill for agents in full, `skills/mergelint.md` as it was when
this binary was built, so it matches the commands that are there. The skill
that skills.sh and the plugins install, `skills/mergelint/SKILL.md`, is
short: it says when mergelint applies and how to install it, and sends an
agent here for the rest. The full skill can also be installed as a file:

```sh
mergelint skill > ~/.claude/skills/mergelint/SKILL.md
```

It names its version in its `metadata`, and tells an agent to read
`mergelint skill` when `mergelint --version` says another. It needs no
`mergelint.toml` and reaches nothing.
`mergelint update` says, after it installs a version, that the skill changes
with it.

## `mergelint help [<command> | config]`

Prints how every command is used, as a command line that is not understood
does, but to standard output and with exit code `0`. With a command, prints
only how that command is used: its options and what they do. `mergelint
<command> --help`, or `-h` anywhere after the command, does the same, and so
do `mergelint --help <command>` and `mergelint -h <command>`. A command it
does not know is a usage error.

`mergelint help config` prints every key `mergelint.toml` can hold, as a
`mergelint.toml` that holds them all, each with a line on what it does. It
is a file mergelint reads without complaint, so a part of it can be copied
into a repository's own.

## `mergelint init [--extends <preset>]... [--check <name>=<command>]...`

Writes `mergelint.toml` in the current directory and never replaces one that
is there.

```sh
mergelint init --check test="cargo test" --check lint="cargo clippy -- -D warnings"
```

- `--extends` names a preset, `mergelint/recommended` when left out. A preset
  no plugin defines is refused.
- `--check` adds a check. Without any, the file gets one check that fails and
  says to replace it: a starter file must not let a change pass before the
  repository has said how it is checked.

mergelint does not guess the commands. Whoever runs `init` knows how the
repository is tested; mergelint does not.

## `mergelint next <change> [--as author|verifier] [--by <name>] [--json]`

Judges the change like `can-merge` and prints one line: the one thing to
do next, and who does it.

```text
author: run `mergelint check 7` in a clean checkout of the head (no checks were recorded at head 4f0c...)
verifier: verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head 4f0c...` (no verdict was recorded at head 4f0c...)
verifier: verify the head at the depth `light` (Read the diff without running anything: is each changed sentence true of the code, and does each changed test check what its name says?), then record it with `mergelint verdict 7 <verdict> --by <your name> --head 4f0c...` (no verdict was recorded at head 4f0c...)
verifier: read the verdict at 9a1b... and verify what changed since it, 1 commit at the depth `light` (Read the diff.), reading `git diff 9a1b2c..4f0c8d` and the messages in `git log --reverse 9a1b2c..4f0c8d`, then record it with `mergelint verdict 7 <verdict> --by <your name> --head 4f0c...` (no verdict was recorded at head 4f0c...)
wait: the CI check "build" has not finished
done: can merge
```

When the repository names depths, the verifier's line says at which one this
change is to be verified and what that depth asks.

The verifier's line names the head by its full hash in the `verdict` it asks
for, so the verdict can be recorded without a checkout of the head and is
refused if the head moves meanwhile. When the commit the verification starts
from is known, the line also says how to read what is to be verified with git,
by full hashes: `git diff <commit>..<head>` and its messages in
`git log --reverse <commit>..<head>` when it builds on an earlier verdict,
`git diff <base>...<head>` for the whole of a commit's change since the
default branch. GitHub's pull requests are read without their base, so for
the whole of one the line says nothing of how to read it; a `[forge] command`
that gives a pull request's `base` and `commits` gets the line a commit gets. The commits
have to be fetched first. A change named `HEAD` is named by the full hash of
the commit checked out in every command `next` and `verify-start` print.

Every finding that stops the merge names who owes it and what they do. The
order is fixed: what the author owes comes first, because it changes the head;
then what nobody here can do, such as CI that is still running; then what a
verifier owes. A finding that comes after the rest, such as a draft's under
`mergelint/not-draft`, changes that: what the author owes, then what a
verifier owes, then that finding, and a wait owed by nobody only after it. A
warning owes nothing.

With `--as`, the answer is for that role: `do: ...` when it is theirs,
`wait: the author acts first: ...` when it is someone else's.

When a verifier has started on the head with `verify-start` and no verdict has
followed, the verdict that is owed is theirs. Another verifier asking is told
to wait, and how to take it over. `--by <name>` says who is asking, so the one
who started gets `do: ...`:

```text
wait: `verifier-b` started verifying this head; take it over with `mergelint verify-start 7 --by <your name> --take-over` only if they have stopped
```

The exit code is `0` whatever the answer; read the line.

With `--json`, the answer is one JSON object. `answer` is `do`, `wait` or
`done`, for whoever asks: without `--as`, `do` means someone has something to
do, and `who` says who. For `do`, and for a `wait` because someone else acts
first, it also gives `who` (`author`, `verifier` or `nobody`), the `action`
with the change and the name filled in, `because`, and `held_by`. When
another verifier holds the head, the answer is `wait` and `because` says who
started and how to take it over, as the line does. A `wait` for something
nobody here can do, such as CI that is still running, gives only `because`:

```json
{"answer": "do", "who": "verifier", "action": "verify the head (Read the diff against what the messages claim and answer, with file and line: is each claim backed by a test that exercises it, is there a change nobody mentions, does anything that held before stop holding or being tested?), then record it with `mergelint verdict 7 <verdict> --by verifier-a --head 4f0c...`", "because": "no verdict was recorded at head 4f0c...", "held_by": null}
{"answer": "wait", "because": "the CI check \"build\" has not finished"}
{"answer": "done"}
```

## `mergelint submit <change> --by <name>`

Writes `mergelint-submit sha=<head> by=<name>`: the author of the change
is the agent of that name, not the account that opened it. Agents that share
one account need it, or every verdict from that account is the author's own.

## `mergelint verdict <change> <verdict> [--by <name>] [--notes <file>] [--whole] [--head <commit>]`

The verdict is `PASS`, `PASS+NOTES`, `FAIL`, `cannot-run` or `not-run`. A
verdict is about the commit it names, so `verdict` has to know which head was
verified, in one of two ways:

- Run at the root of a checkout of the change's head. It refuses, like
  `check <change>`, when the checkout has uncommitted changes or is not at
  the head.
- Or name the head that was verified, `--head <full hash>`, and run it in any
  checkout of the repository; a verification that only reads the change needs
  no checkout of its head. It refuses when the change's head is any other
  commit by then, and does not ask the checkout to be clean or at the head;
  `HEAD` as the change still names the commit checked out. The rules it
  reads are those of the default branch's `mergelint.toml`, as for every
  command that judges.

Writes `mergelint-verdict sha=<head> verdict=<verdict>`, with `by=<name>` when
given, as a comment on the pull request or the commit, and prints
`recorded <verdict> at <sha>`, followed by ` by <name>` when one is given.
A name is letters, digits, hyphens, underscores and dots, and does not begin
with a hyphen. When the repository names depths, the record also carries the
depth this change is asked for, `depth=<name>`, and the comment says what that depth
asks. Where the repository lets a verdict build on an earlier one and one is
there to build on, the record says `after=<commit>` and the verdict is about
what changed since; `--whole` says the whole change was verified instead. See
"Verifying again after a verdict".

`--notes <file>` puts the file's text in the same comment, under "What was
verified": what was run and what was seen. A verdict and its evidence are then
one comment. The text is for readers and is never read as a record; it may be
60,000 characters at most.

The command records what it is told. Whether the verdict counts is for the
rules: `pstack/author-not-verifier` does not accept the author's own.

## `mergelint verify-start <change> --by <name> [--take-over]`

Says that `<name>` has started verifying the change's head, so that two
verifiers do not do the same work. Run it before verifying.

```text
depth: light (Read the diff without running anything: is each changed sentence true of the code, and does each changed test check what its name says?)
started: verifier-a is verifying 4f0c...; record the verdict with `mergelint verdict 7 <verdict> --by verifier-a --head 4f0c...`
```

Writes `mergelint-verify-start sha=<head> by=<name>` as a comment and reads the
change again. The last line is the answer: `started: ...` with exit code `0`
when the head is this verifier's, `wait: ...` with exit code `1` when another
verifier has it. The `depth:` line is there when the repository names depths.
Where the verification builds on an earlier verdict, the comment says since
which commit, as the `since:` line does.
When the change can merge already, nothing is written and the line is `done:
can merge; there is nothing to verify at <sha>`. When the start was written
and does not hold, because the head moved, a verdict came in, or the account
that wrote it may not record here, or when it could not be read back, the
exit code is `3` and standard error says which. When the start holds and
where the change stands could not be worked out, standard error says that,
as after any other record.

- Whoever started first has the head until a verdict is recorded at it. Of two
  who start at the same moment, the one whose comment the forge shows first
  has it, and the other is told to wait although its comment was written too.
- A verifier who already has the head is told so again; nothing is written.
- `--take-over` is for when the one who started has stopped. It writes
  `from=<their name>` and has the head from then on. mergelint has no clock
  and cannot tell that a verifier is gone: whoever runs the verifiers decides.
- A new commit is a new head that nobody has started on.

Starting is not required. `verdict` records what it is told whoever started,
and `can-merge` does not read who started; only `next` does.

## `mergelint rules`

Prints one line per rule, `<plugin>/<name>  <summary>`, with `(asks an oracle)`
after a rule that asks a question, then one line per preset. It lists what the
plugins define; rules declared in `mergelint.toml` are not listed yet.
