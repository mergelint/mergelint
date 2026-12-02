# Concept

mergelint is a linter for changes. It does not judge the code in a change; the
checks a repository runs and the verifier who reads the change do that. It
reads how the change was verified on its way to `main`, and what the change
does to that verification, and says whether that is enough.

It exists because agents now write most of a change and say "done" in prose. A
team that lets agents work in parallel needs the process to be held by something
that does not forget, does not get tired and does not take the author's word.
Agents do the work; mergelint holds the process.

## What it answers

- Did the checks run, and on the commit that is the head now?
- Did someone other than the author give a verdict, and does it still cover the
  head?
- Does the change loosen what it is judged by?
- Can this change merge? If not, what is the one next thing to do, and who does
  it?
- Looking back: which merged changes got through without what the rules ask for?

## Principles

1. **Facts and mechanics in the core, opinions in plugins.** The core knows what
   a change, a record and a finding are. Which rules a team follows is a preset
   and a `mergelint.toml`.
2. **Collect, then judge, then report.** A rule is a pure function over facts.
   It reads no file, calls no service and asks no model.
3. **State is derived.** Where a change stands is computed from its records each
   time. Nothing keeps a second copy that can drift.
4. **Records are structured and bound to a commit.** A record is one line with
   the full commit hash. Prose in a description is never evidence.
5. **Agnostic.** No agent, model, harness or forge is assumed. The contract is
   a command line and JSON.
6. **No knowledge of other tools.** A repository declares the commands that
   check it. Knowledge of a particular tool lives in a preset.
7. **It never launches an agent.** It tells whoever asks what is true and what
   comes next.
8. **One file to start.** A server, CI and git hooks are additions a team may
   choose. Nothing installs a hook by default.
9. **Success is silent.** Failure says what failed and what to do, once.
10. **A rule that cannot show it is worth its cost is removed.**
11. **A human decision needs a human path.** An account is not authority; an
    agent acting through a person's account has not approved anything. A
    review on the forge counts only from the accounts a repository names, and
    tells a person from an agent only while agents work through accounts of
    their own.
12. **The code is for the checks and the verifier to judge.** Whether code
    is right, the checks a repository runs and the verifier who reads the
    change say; mergelint records that the checks passed and what the
    verifier found, and at which commit. What it reads of a change's files is
    what the change does to its own verification, which no check of the code
    at one commit can see, since a check passes as well once a change has
    weakened it. While `mergelint/rules-not-loosened` is on, it reads the
    change's `mergelint.toml` this way, when the change touches it, against
    the default branch's, for whatever it loosens of the process: rules,
    checks, depths, who may record and the rest, as
    [commands.md](commands.md#a-change-that-loosens-the-rules) lists. While a
    rule that reads them is on, it reads the lines a change adds and removes
    too, for a test it skips, for instance.

## Questions, and what may answer them

Some rules cannot be decided from structure: whether a description gives a
reason, for instance. Such a rule asks one yes/no question, and an oracle, a
small model behind a port, returns the probability of yes. The answer is a fact
like any other: collected before judging, then judged by fixed thresholds.

A question can only add a finding. It can never remove one or stand in for a
record. An answer that is unsure, or missing, is a warning and never blocks:
a machine with no oracle configured, or one that cannot reach it, still judges
every other rule and says which questions went unanswered. A rule that asks is
off unless a repository turns it on. With an oracle configured, the text the
rule asks about leaves the machine; without one, nothing does.

Who answers, in order:

1. The oracle, when one is configured. mergelint asks it directly, so the
   answer does not rest on anyone's word.
2. Otherwise whoever verifies the change: a second agent, a subagent that did
   not write the code, or a person, each answer a record at the head, like a
   verdict.
3. Otherwise nobody, and the rule warns.

An answer from the change's author never counts. mergelint cannot prove that
two agents are different; it reads the actor a record names, as it does for a
verdict. The first and the third are built; a verifier cannot record an
answer yet.

## What it leaves alone

- Writing or fixing code, and judging whether it is right: style, bugs,
  secrets and coverage are for the checks a repository declares and for the
  verifier.
- Running or scheduling agents.
- Being the issue tracker. Items and ownership stay where a team keeps them and
  are reached through adapters.
- Requiring CI. Running in CI is a later step a team may take.

## Adopting it

1. `audit`: lint the changes already merged. A `mergelint.toml` and nothing
   else; no behaviour change.
2. `can-merge`, `next`, `check`: agents and people ask it what is true and
   what is next.
3. `land`: the one way a change merges.
4. In CI, recompute the rules only.
5. In CI, run everything.

Each step is useful without the next.
