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

## What a branch of several commits is, without a pull request

A commit is judged alone: its message, its files, its records. When several
commits are pushed to a branch and `main` is moved to the last, the checks ran
on the whole tree and so cover them all, but rules about paths and about the
description see only the last commit. A pull request is judged as the whole
range. Leaning towards letting a commit be judged against a base, so that a
branch is one change.
