# Open questions

Undecided. An entry leaves this page when it is decided and its page under
`docs/` says so.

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

## Whether the forge's own check results are facts

A `checks` record says what its writer ran. The result a forge reports for the
head, from CI, does not rest on the writer's word. Leaning towards collecting
it as a fact and adding a rule that requires it, off by default because CI is
not required.
