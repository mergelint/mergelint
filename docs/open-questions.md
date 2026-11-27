# Open questions

Undecided. An entry leaves this page when it is decided and its page under
`docs/` says so.

## Whether a record carries across a rebase

A verdict at an earlier commit could still cover the head when replaying the
same patch on the new base gives exactly the head. Not built; today only a
record at the head covers it.

## Whether a heading is found the way Markdown shows it

A rule that looks for headings, `pstack/pr-body-format` or one declared with
`require = { heading = "..." }`, takes every line that begins with `#` for
one, including a line shown as code or hidden in a comment, so a quoted
example can be read as part of the description's outline. Telling such
lines apart was tried by reading the description line by line, and that
lost headings Markdown shows: a fence can open inside a list item or a
quote, where its indentation is counted from the item, so where a block of
code ends cannot be told without reading the blocks that hold it. Doing it
right means a Markdown parser, which would be the first outside dependency
of a crate that judges. Not decided.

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
