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

## How someone outside adds a forge

An adapter is compiled into the binary, so GitLab support today means a folder
under `adapters/` in this repository.

Leaning towards a command as well: `mergelint.toml` names an executable,
mergelint asks it for a change and reads JSON in the shape of the model's
`Pull`, and asks it to write a record. Any language, no build of mergelint.
Adapters for the forges most teams use stay in this repository.
