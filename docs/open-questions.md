# Open questions

Undecided. An entry leaves this page when it is decided and its page under
`docs/` says so.

## Which command comes first

Leaning towards `audit` and `can-merge`: they need no change in how a team
works, and they exercise collecting and judging end to end.

## How an oracle is configured

Which table of `mergelint.toml` names the oracle and its model, and which
environment variable holds its key. The model is pinned by the repository so
the same question keeps the same judge.

## Whether a record carries across a rebase

A verdict at an earlier commit could still cover the head when replaying the
same patch on the new base gives exactly the head. Not built; today only a
record at the head covers it.

## What `pstack/pr-body-format` requires

It checks length and the order and names of headings. Whether every heading is
required is not settled.
