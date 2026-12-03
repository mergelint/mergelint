---
name: mergelint
description: Use mergelint to check, record and judge a change on its way to main, in a repository that has a mergelint.toml at its root, or when the user asks to set mergelint up. There, use it before saying a change is done or ready, when opening or updating a pull request, when asked to verify or review someone else's pull request, and before merging anything.
license: MIT OR Apache-2.0
metadata:
  version: "0.2.7"
---

# mergelint

mergelint is a linter for changes. It does not judge the code; the
repository's checks and the verifier do. It reads how a change was verified
(which checks ran on which commit, who gave the verdict) and whether the
change loosens the rules, and says whether that is enough to merge. The rules are in `mergelint.toml` at
the root of the repository. You do the work; mergelint holds the process.

Never say a change is done, ready or mergeable on your own judgement when this
repository has a `mergelint.toml`. Ask mergelint and repeat what it says.

## Before anything

1. Look for `mergelint.toml` at the root of the repository. If there is none,
   mergelint is not used here: do not run it and do not bring it up, and go on
   as the repository's own ways say. Only when the user asks to set it up,
   propose the commands this repository is tested with, since which rules a
   repository follows is theirs to decide, and once they agree:

   ```sh
   mergelint init --check test="<the command that runs the tests>"
   ```

   Add `--check <name>="<command>"` for each further check (lint, types), and
   `--extends pstack/recommended` if the team follows pstack.

2. `mergelint --version`. If the command is missing, install it, or tell the
   user when you may not install software:

   ```sh
   curl -fsSL https://github.com/mergelint/mergelint/releases/latest/download/install.sh | sh
   ```

   It puts `mergelint` in `~/.local/bin`.

3. This skill is for the version in its `metadata` above. When
   `mergelint --version` says another, the commands may differ from what is
   written here: read `mergelint skill`, which prints the skill for the version
   installed, and follow that instead. `mergelint update` installs the newest
   version, when the user wants it.

4. Commands that read or write a pull request need a way to reach GitHub:
   `GITHUB_TOKEN` or `GH_TOKEN` in the environment, or the GitHub CLI `gh`
   installed and signed in. If a command says neither works, or anything else
   about the setup fails, run `mergelint doctor` and tell the user what it
   says is to fix.

5. A rule that asks a question, marked `(asks an oracle)` in
   `mergelint rules`, is answered by TypeSafe's Jev when `mergelint.toml` has
   `[oracle] use = "jev"` and `TYPESAFE_API_KEY` is in the environment.
   Without the key that rule only warns. Never write the key into a file or a
   command line; tell the user to put it in the environment.

## What a `<change>` is

A pull request (its number, its URL or its branch) or a commit (its full hash,
its URL, or `HEAD` for the commit checked out here). Use the pull request when
there is one. A commit must be pushed before mergelint can read or record on it.

A commit stands for everything between the default branch and itself. If three
commits were pushed to a branch, naming the last one names all three. When that
is 300 files or more, mergelint refuses and asks for a pull request.

A pull request opened from a fork is named by its number or URL, never by its
branch. A branch name has to match exactly, letter case included. A pull
request that is closed or merged is not judged, recorded on or landed: the
command exits `3` and says which it is.

The commands read and write on the repository `GITHUB_REPOSITORY` names as
`owner/name`, or else the one the `origin` remote points at, with the token in
`GITHUB_TOKEN` or `GH_TOKEN` and otherwise through the GitHub CLI's login. A
record you write goes there.

Never pass an empty name. In a checkout that is on no branch,
`git branch --show-current` prints nothing; use `HEAD` there.

## Reading the answer

Every command ends with one line that is the answer, and an exit code:

| Exit | Meaning |
| --- | --- |
| `0` | yes: checks passed, the record was written, the change can merge |
| `1` | no: a check failed, the change cannot merge, `ready` found something still owed, `doctor` found something to fix |
| `2` | you wrote the command wrong; read the usage it printed |
| `3` | it could not run; the message says what to fix. This is never a yes |

Act on the last line and the exit code. Do not infer a yes from anything else.
A program that runs mergelint can ask `can-merge` and `next` for `--json`
instead of reading lines; the exit codes are the same. `can-merge --json` also
gives the records the rules read: the newest checks records and the newest
verdict at the head, a carried one included, the commits it replaces and
the `verify-start` records at the head, each record with every `key=value` of
its line under `fields`, under `verify` the depth the change is to be
verified at, and as `onto` the commit the branch it lands on is at.

A command that records also prints a line starting `now:` just before the last
one. It says whether the change can merge with that record in place and, if
not, the next thing to do and whose it is. If it is yours, do it; if it is
someone else's, stop. When the line is missing, the record was still written
and standard error says why; ask `mergelint next <change>`.

## When you do not know what to do next

`mergelint next <change> --as author` (or `--as verifier --by <your name>`)
prints one
line:

- `do: <action>`: do exactly that, then ask again.
- `wait: <reason>`: it is not your turn. Stop; do not do someone else's part,
  and do not poll in a loop. Say what you are waiting for.
- `done: can merge`: nothing is owed.

Ask it instead of working out the state yourself from the pull request.

## If you wrote the change

1. While working, run `mergelint check` as often as you like. It runs every
   check in `mergelint.toml` on the files as they are and records nothing.
2. When it ends with `checks passed`, commit, push, and open the pull request.
3. `mergelint check <change> --by <your name>` records the result at the
   head and that you are the author, in one comment. Use one name and keep it.
   It refuses unless the checkout is clean and at the pull request's head.
   When some checks run only on another machine, each machine runs
   `mergelint check <change> --only <names>` for the checks it can run;
   `mergelint next` names the checks still missing and the `--only` for
   them. When none of the names is for the paths the change touches, it
   prints `nothing to run here; nothing was recorded` and exits `0`: that
   machine owes this change nothing. A run with `--only` never records that
   the head replaces an earlier commit; after a rebase, carrying a verdict
   needs a run of every check.
4. Hand the pull request to a verifier. **Do not record a verdict on your own
   change**, under your name or any other. A verdict from the author does not
   count, and inventing a second name defeats the one thing this tool is for.
5. `mergelint can-merge <change>` tells you where the change stands. Each
   line before the last is a finding: the rule, and what is missing. Fix what an
   `error` names, then run it again. After a new commit, the checks and the
   verdict are needed again at the new head.
6. After a rebase that changed nothing of your own, a repository may let the
   verdict you already had carry over (`[records] carry = "same-patch"` in
   `mergelint.toml`). Run `mergelint check <change> --by <your name>` at the
   new head, in the checkout where you rebased. For a commit without a pull
   request add `--replaces <full hash of the head before the rebase>`. When
   the output says `the same change as ..., replayed on a new base`, the head
   was recorded as replacing that commit. When it says `not recorded as
   replacing`, it says why. When the replay `does not give the files of this
   head`, or `does not apply cleanly`, something differs and the change needs
   a verdict again; do not try to make it say otherwise. When a commit `is not
   in this checkout`, or git says why it `could not replay it`, run it where
   you rebased, in a full clone. When there is no verdict there, or neither
   the forge nor the verdict says what the change was based on, the verdict
   cannot carry. A rebase that needed a hand, or one of the
   repository's own merge drivers, to apply is never the same change. Then ask
   `mergelint can-merge`. Never assume a verdict carried. A check marked
   `reuse = "paths"` that was not run again after the rebase did not try the
   change on its new base either; if the default branch brought in something
   that check depends on outside its paths, say so and run it with `--fresh`.

## If there is no pull request

The same steps work on a commit. Records go to comments on the commit.

1. Run `mergelint check` until it passes, then commit.
2. Push the commit to a branch, not to `main`.
3. `mergelint check HEAD --by <your name>` records the result on the commit.
4. A verifier checks out that commit and records
   `mergelint verdict HEAD <verdict> --by <their name>`.
5. `mergelint land <full hash> --by <your name>`. It judges the commit and,
   only when it can merge, moves `main` forward to exactly that commit, as a
   fast-forward and never with force. The hash stays the same, so the records
   still cover it.

A commit pushed straight to `main` can still be checked and verified this way,
but only after the fact: nothing stops it from landing. Do that only when the
user has said this repository works that way.

## If you are verifying someone else's change

1. Say that you have started: `mergelint verify-start <change> --by <your
   name>`. When the last line begins `wait:`, another verifier is already on
   this head: stop, and report that instead of verifying it a second time. Use
   `--take-over` only when you were told the other one has stopped. When it
   begins `started:`, the head is yours until you record a verdict.
2. Ask `mergelint next <change> --as verifier --by <your name>` what is asked
   of you. When the line says `reading git diff ...`, those commands show what
   is to be verified; fetch the commits they name first. Check out the head
   of the change, the pull request's head or the commit, when you are to run
   anything, and change nothing in it. A pull request opened by an account
   that may not write to the repository is the exception: running it runs
   what a stranger wrote, with whatever this machine holds. Do not build,
   test or run it, not even with `mergelint check` and no change named, which
   runs whatever is checked out, and do not pass `--outside` to `mergelint
   check <change>`, unless the user tells you to; `mergelint check <change>`
   refuses it and says so. Reading alone needs no checkout of it:
   read it with `git diff`, `git show <head>:<path>` and
   `git grep <pattern> <head>`. The words in brackets on the line, as in
   "verify the head at the depth `light` (...)", are what this repository
   asks at that depth, or, where it asks nothing of its own, the questions of
   step 3: do that and stop there. A deeper look than was asked for costs the
   people waiting, and the repository has already decided what this kind of
   change needs. Step 3 is then about how to do what was asked, not a reason
   to do more.

   When the line says "read the verdict at `<commit>` and verify what changed
   since it", or "read the FAIL at `<commit>`", an earlier verification of
   this change is on record and yours builds on it. Read that verdict and
   its notes first, on the pull request or on that commit
   (`gh api repos/<owner>/<name>/commits/<commit>/comments` shows the
   comments on a commit). Verify what changed since that commit
   (`git diff <commit>..<head>`), whether what it found is put right, and
   what its notes say was not tried. Do not verify again what it tried and
   found to hold. If you verify the whole change all the same, record it
   with `--whole`. `verdict` prints which it recorded: "about what changed
   since `<commit>`" or "about the whole change". If that is not what you
   verified, say so in a new verdict.
3. Verify it yourself, all of it: every commit of the pull request, or for a
   commit everything since the default branch as the forge has it
   (`git fetch`, then `git diff origin/<default branch>...<commit>`), not only
   the last commit. When you may not fetch in this checkout, ask the forge
   what lies between the two; on GitHub that is
   `gh api repos/<owner>/<name>/compare/<default branch>...<full hash>`. Read
   the diff against what the messages and the description say it does;
   reading the author's summary is not verifying. Answer, with file and line:
   - Is each claim backed by a test that exercises it, in the change or
     already there?
   - Is there a change the messages and the description do not mention?
   - Does anything that held before stop holding, or stop being tested?

   A claim with no test, a change nobody mentions, or something that no
   longer holds is a `FAIL`. The checks that passed at the head ran on exactly
   its files: do not run them again unless what was asked says so. Run or try
   something yourself, in a checkout of the head, when what was asked says
   so, or when a claim can be settled no other way.
4. Write what you ran and what you saw to a file outside the checkout, then
   record your verdict at the root of the checkout:
   `mergelint verdict <change> <verdict> --by <your name> --notes <that file>`

   Like `check <change>`, it refuses unless the checkout is clean and at the
   head of the change, so leave nothing behind in it. When you verified
   without a checkout of the head, add `--head <full hash of the head you
   verified>` and run it from any checkout of the repository; it refuses when
   the head has moved since, and then the new head needs verifying. Keep the
   notes under 60,000 characters.

   Always give `--by`. A verdict that names nobody, from an account the
   author also uses, counts as the author's own. The notes go into the same
   comment as the verdict, so one comment holds both.

   | Verdict | When |
   | --- | --- |
   | `PASS` | you tried it and it holds |
   | `PASS+NOTES` | it holds; you have notes that should not block it |
   | `FAIL` | you tried it and it does not hold |
   | `cannot-run` | you could not run what you needed to; say why in the notes |
   | `not-run` | you did not try |

   `cannot-run` and `not-run` are honest answers and never count as a pass. Do
   not write `PASS` for something you could not run.
5. If you comment on the change by hand as well, do not begin the comment with
   `<!--` or with a word that starts `mergelint-`: a comment that opens that way
   is read as a record.

## Merging

Merge with `mergelint land <change> --by <your name>`, not by hand. It judges
the change as `can-merge` does, lands it only when it can merge, at exactly
the commit it judged, and records that it landed. For a commit without a pull
request it moves the default branch forward to that commit, never by force.
When the repository's own tools write the commit message, pass it with
`--message-file <file>`: the first line is the title, the rest the message,
and mergelint adds the records as trailers. When the message says something
about the records, such as the verdict, have a command write it instead with
`--message-command <command>`: it reads the change as it lands, as JSON with
the trailers to come, and prints the message, so a verdict recorded while
`land` runs cannot leave the message saying another. On GitHub either is
refused for a change named by a commit's hash, which lands with its own
message. When you
checked and had the change verified at a head you know, pass it with
`--head <full hash>`: nothing lands, with exit code `3`, when the change's
head is another. When you checked it merged onto a commit of the branch it
lands on, the `onto` of `can-merge --json`, pass that with `--onto <full
hash>`: nothing lands when the branch is at another.
After the rules' commands run, `land` reads the change again, so a verdict or
a label that arrives meanwhile counts, and a head that moved lands nothing; so
does a branch it lands on that moved meanwhile, and then you run `land`
again. When what the commands read changed meanwhile, they run once more on
the change as it then is; when it changes again, nothing lands, and you run
`land` again once it holds still. Where a rule's command judges the change,
nothing runs or lands while the forge does not say which commit that branch
is at.

When its last line begins `landed`, the change is in. Lines above it that
begin `warn` are what it was landed with; say so when you report the landing.
A change to `mergelint.toml`, or to a file `protect` names, is always asked
for the deepest depth; `next` says which. When `next` says `wait: it loosens
the rules`, stop: a person decides on that, and merges it themselves or, when
the finding names people, approves the pull request at its head, after which
`land` lands it. Tell the user what it loosens and who may approve it; do not
land it another way, and do not split the change to get past it. A finding
that says a rule `keeps the change for a person to decide` is the same: tell
the user who may approve it, and wait. So is one that says skipping a test,
taking a test away or silencing a linter `is a person's decision`, unless
you did not mean it: then undo it as the finding says.
A warning `not judged here: ... runs only in mergelint land and mergelint
can-merge --at land` names a rule left for `land`: `can merge` without
`--at land` does not promise that one, and `land` refuses with its findings
when it finds something.
It lands only a change of the repository you are in. When it ends `nothing
was landed`, the lines above say why: do not merge it another way; report the
findings. Exit code `3` means it could not land for another reason, such as
the head or the default branch having moved; read the message. When GitHub
refuses or loses its answer, `land` reads back whether the change is in, and
lands and records it when it is. When the message says the change `may be
landed`, look at the pull request or the default branch before you run `land`
again.

If you only want to know, `mergelint can-merge <change>` judges without
landing. `--at land` also runs the rules a repository leaves for `land`, as
`land` would, and refuses with exit code `3` where `land` would: when a
rule's command judges the change and the forge does not say which commit
the branch it lands on is at.

A draft pull request is verified as a draft. Once `next` tells you to, run
`mergelint ready <change>`: it marks the draft ready for review only when
nothing you or a verifier owes is left, and says what is when it does not. It
marks only a change of the repository you are in.

`can merge` means the rules this repository turned on found nothing that stops
the merge. It does not mean you may skip a step the user asked for.

## Do not run things twice

- A check that passed is remembered for the exact files it ran on. Running
  `mergelint check` again without changing a file skips it and says so. After
  a passing `mergelint check`, commit and push without editing anything, and
  `mergelint check <change>` records the pass without running anything. When
  it says on standard error that passes are not remembered here, every check
  runs every time, because git could not work out the files' tree (it needs
  2.34 or newer); tell the user rather than working around it.
- Run the checks through `mergelint check`, not by calling the test command
  yourself first. Calling it yourself is a second run that nothing remembers.
- A check that names paths with `when.paths` runs only when the change, or
  for `mergelint check` without a change the work in the checkout, touches
  them. When git cannot say where the work left the default branch, or
  cannot list the paths, `mergelint check` runs it anyway and says so on
  standard error. One that also says `reuse = "paths"` is not run again
  while the files under its paths are as they were when it passed, after a
  rebase too: `not run again, passed earlier on exactly these files under
  their paths`.
- Do not run `mergelint check` in a loop while nothing changes.
- Do not verify a head another verifier has started on. `mergelint
  verify-start` and `mergelint next --as verifier` both say when one has.
- Use `--fresh` in two cases only: something the files do not show has changed
  (a tool was upgraded, a dependency outside the repository moved, the
  environment is different), or you are verifying someone else's change and
  need a run of your own.

## Do not work around it

- Never write a record by hand in a comment. Records come from the commands.
- Never pass `--outside` unless the user has said to run that pull request.
- Never skip, ignore, focus or delete a test to get a check to pass. When
  `mergelint/tests-not-skipped` names a line, or `mergelint/tests-not-removed`
  says tests were taken away, the finding is owed by nobody: it is a
  person's decision. If you did not mean it, put them back. If the task
  needs it, leave it, tell the user why, and let them merge the change or
  approve it. The same goes for a linter silenced, which
  `mergelint/lints-not-silenced` finds: fix what the linter found instead,
  unless the user asked for it.
- Never approve a pull request on the forge, even when the account you work
  through may. An approval is a person's decision, and one of the `people`
  of `mergelint/rules-not-loosened`, or of a rule that requires `approval`,
  lands a change a person is to decide on.
- Never edit `mergelint.toml` to loosen, turn off or remove a rule so that a
  change passes. If a rule looks wrong for this repository, say so to the user
  and let them decide. A change is judged by the `mergelint.toml` on the
  default branch, so a rule it changes counts only once it has landed; its
  `[checks]` are the ones `mergelint check` runs.
- Never report a `3` as a pass, or a `warn` as nothing. A `warn` that says
  `not judged` means a question went unanswered; say so, and do not answer it
  for the tool.
- When `can-merge` says something is missing, do that thing. Do not argue with
  the finding in the pull request description; rules do not read prose. A
  rule may be a command the repository runs; its findings are answered the
  same way, and one saying the command `could not judge this change` is for
  whoever looks after that command, not a reason to work around it.

## Commands

| Command | Does |
| --- | --- |
| `mergelint check` | runs the checks on the files as they are; records nothing |
| `mergelint check <change> --by <name> [--replaces <commit>] [--outside]` | runs them at the head; records the result and the author, and after a rebase whether the head is the same change as that commit; `--outside` runs a pull request from an account that may not write here, only when the user says so |
| `mergelint submit <change> --by <name>` | records who the author is, on its own |
| `mergelint verify-start <change> --by <name>` | says you have started verifying the head; tells you to wait when someone else has |
| `mergelint verdict <change> <verdict> --by <name> --notes <file> [--head <commit>]` | records a verdict at the head, with what was verified |
| `mergelint can-merge <change>` | judges the change by the rules |
| `mergelint ready <change>` | marks a draft ready for review once nothing you or a verifier owes is left |
| `mergelint land <change> --by <name> [--message-file <file> \| --message-command <command>] [--head <commit>] [--onto <commit>]` | judges it and, only when it can merge, merges it at the commit it judged, which `--head` names when given, onto the commit `--onto` names when given |
| `mergelint next <change> --as <author\|verifier> --by <name>` | the one next thing to do, for you |
| `mergelint audit` | judges the last changes that reached the default branch, with or without a pull request, by today's rules; changes nothing |
| `mergelint stats [--json] [--compare <commit> \| --check]` | how those changes went: verdicts that failed first, time from the first checks to landing, the files most touched, the time each check takes and what it caught, reverts, CI that failed after landing; `--compare` splits them at a commit to judge a change to the process, `--check` exits `1` when `[budget]` is overspent; changes nothing |
| `mergelint init --check <name>=<command>` | writes a first `mergelint.toml` |
| `mergelint update [--check]` | installs the newest release in place of this one; only when the user asks |
| `mergelint skill` | prints this skill as the installed version has it |
| `mergelint <command> --help` | prints how that command is used; `mergelint help` prints every command, `mergelint help config` every key of `mergelint.toml` |
| `mergelint doctor` | says what is set up here and what to fix; run it first when a command fails to reach the forge or a check is not found |
| `mergelint rules` | lists the rules and presets that exist |

`mergelint audit` lists the default branch newest first. A line that begins
with `#` is a merged pull request. A line that begins with twelve digits of a
hash is a change that had no pull request: the commits its records say it runs
since, or that one commit when it has no such record. A commit pushed with no
records shows up there as stopped; that is the audit saying it landed
unverified, not an error to fix after the fact. The last line, `not judged by
audit`, names the rules on that it cannot judge for a change already landed;
say so when you report what the audit found.
