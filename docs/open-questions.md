# Open questions

Undecided. An entry leaves this page when it is decided and its page under
`docs/` says so.

## Whether a record carries across a rebase

A verdict at an earlier commit could still cover the head when replaying the
same patch on the new base gives exactly the head. Not built; today only a
record at the head covers it.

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

Once `main` has moved to a commit, the range is gone: the commit is judged
alone from then on. A record written when it lands, naming the base, would keep
it.

## How audit sees changes that had no pull request

`audit` lists merged pull requests. Commits that reached the default branch
without one are invisible to it, and moving a branch forward leaves no mark in
the history of where one change ended and the next began.

Leaning towards two steps. First, walk the default branch and take each commit
that carries records as the head of a change, reaching back to the one before
it or to a merged pull request; commits with no records after them are changes
that landed unverified. Second, write a record when a change lands that names
its base, so the boundary is stated and not inferred.
