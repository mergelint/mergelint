# Open questions

Undecided. An entry leaves this page when it is decided and its page under
`docs/` says so.

## Whether a heading is found the way Markdown shows it

`pstack/pr-body-format` takes every line that begins with `## ` for a
heading, and a rule declared with `require = { heading = "..." }` every line
that begins with `#`, a line shown as code or hidden in a comment included,
so a quoted example can be read as part of the outline. Some headings that
Markdown shows are not found: one indented by up to three spaces, one
underlined with `===` or `---`, one inside a quote or a list item. One line
at a time cannot tell these apart: a fence can open inside a list item or a
quote, where its indentation is counted from the item, so where a block of
code ends depends on the blocks that hold it. Finding headings as Markdown
shows them needs a Markdown parser, which would be the first outside
dependency of a crate that judges. Not decided.

## Letting CI stand in for the checks of a bot's pull request

`mergelint/checks-pass-at-head` counts only a checks record at the head,
which `mergelint check` writes by building the change where the person or
agent who checks it works. `mergelint/ci-passes` reads CI, but as a further
requirement, never in place of that record. Building a bot's pull request
that brings newer dependencies runs code from outside on a machine that holds
keys, so this repository merges Dependabot's pull requests on the forge, past
mergelint, once a reading of the diff finds nothing and CI passes. A
`mergelint.toml` could instead name a CI job whose pass at the head counts as
a check's record for a bot's pull request, so it lands through mergelint
without running anything locally. Not decided: whether a CI result may stand
in for a record at all, how the bot is named, and what its long descriptions
owe `pstack/pr-body-format`.

## Telling a default branch without mergelint.toml from a stale one

A checkout's own `[forge] command` runs only while git shows no
`mergelint.toml` on the default branch, at `refs/remotes/origin/HEAD`. That
reference can mislead in two ways. Stale, naming an old branch that has no
`mergelint.toml`, it shows none, and the checkout's own command runs as it
would before the first one lands; `mergelint doctor` warns of that, but its
advice to fetch does not move a stale reference. Naming the change's own
branch, it shows the change's own `mergelint.toml`, which is then taken for
the default branch's, so the change's command runs and nothing warns. In
either case `check`, `can-merge` and `next` say nothing. Not decided whether
to compare the reference with what the remote says, refuse when it names the
checked-out branch, or warn from every command.

## A person's approval while agents use the person's account

`mergelint/rules-not-loosened` takes a person's approval as a review on the
forge from one of its `people`, which tells a person from an agent only when
agents work through accounts of their own. A team whose agents use a person's
account has no way to approve, and the change waits for that person to merge
it on the forge. A proof only a person can give, such as a signature from a
key that needs a touch, would work with one account and for a commit without
a pull request. Not decided whether to build it, or what it signs.

## What `pstack/pr-body-format` requires

It checks length and the order and names of headings. Whether every heading is
required is not settled.

## What describes a change of several commits, without a pull request

A commit stands for everything since the default branch, and its paths are
judged that way. Its title and description are still only the last commit's
message, so a rule about the description, such as a required heading, has to be
met there. A pull request has one description for the whole. Leaning towards
giving rules every message in the range, and letting each say whether it wants
one of them to qualify or all.

Once `main` has moved to a commit, the commit is judged alone from then on,
although its records still say since which commit they were written for.
Whether `can-merge` should take the range of a landed commit from them is not
settled.
