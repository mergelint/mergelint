# Security

Report a vulnerability privately, through GitHub's private vulnerability
reporting: the Security tab of this repository, then Report a vulnerability.
Please do not open a public issue for it. Say what is affected, how to
reproduce it, and the version (`mergelint --version`); the answer comes on the
report itself.

## What mergelint runs and reads

- `mergelint check` runs the commands under `[checks]` in the checkout's
  `mergelint.toml`, and a rule declared with `run` runs its command, with the
  environment of the machine. Treat them as you would a build script.
- `mergelint check <change>` does not run the checks of a pull request opened
  by an account that may not write to the repository, unless `--outside` is
  given. That is a person's decision: those commands are a stranger's.
  A `[forge] command` is taken from the default branch's `mergelint.toml` as
  git has it at `refs/remotes/origin/HEAD`; where git cannot show it, the
  command is not run at all. Only while git shows no `mergelint.toml` on the
  default branch, before the first one lands, is the checkout's own command
  used, and `mergelint doctor` warns of it: check no one else's change there
  until then.
  `mergelint check` with no change named runs whatever is checked out, and so
  does any test run by hand: try a pull request from outside only where no
  token or key is, such as a container or a machine kept for it.
- Records count only when an account that may write to the repository, or one
  named in `[records] writers`, wrote them.
- It reads `GITHUB_TOKEN`, `GH_TOKEN` and `TYPESAFE_API_KEY` from the
  environment to reach GitHub and the oracle. They are no part of any record
  it writes.

## Releases

A release is built by the release workflow from a version tag, and carries
`SHA256SUMS`. `install.sh` and `mergelint update` check the binary against it
before they install it. See [docs/releasing.md](docs/releasing.md).
