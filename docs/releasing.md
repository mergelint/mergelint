# Releasing

A release is a git tag `v<version>` on `main`. Pushing it runs
`.github/workflows/release.yml`, which builds mergelint for each machine and
publishes the GitHub release; no other workflow builds or publishes one.

## Cutting one

1. Change the version in `Cargo.toml` (`[workspace.package]`), `plugin.json`,
   `.claude-plugin/plugin.json` and the `metadata` of `skills/mergelint.md`,
   in one change that lands as any other.
   `cargo xtask rules` fails while they disagree.
2. Tag the commit on `main` that carries it and push the tag:

   ```sh
   git tag v0.2.0 <commit>
   git push origin v0.2.0
   ```

The workflow refuses a tag that is not the version in `Cargo.toml`.

## What the workflow does

- Builds `mergelint-cli` with `--release --locked` for
  `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`, each on a
  Linux runner of its own kind, statically linked against musl, and for
  `aarch64-apple-darwin` and `x86_64-apple-darwin` together on the newest
  macOS runner, `macos-latest`, since a pinned macOS image is retired in
  time, and its jobs then fail before they start. Each binary its runner can
  run is run once with `--version`; the x86-64 Apple one is built on an ARM
  runner and not run there.
- Publishes the release with the four binaries, named `mergelint-<target>`,
  `install.sh`, and `SHA256SUMS` over all of them, with notes GitHub writes
  from the merged pull requests and commits.
- Once published, installs it with the release's own `install.sh` through
  `curl` on Linux x86-64, Linux ARM and macOS, and fails unless the installed
  binary says the tag's version.

Every job has a time limit, and two pushes of one tag never run at once.
macOS minutes cost the most, so both Apple targets share one job.

## What a release is for

- `install.sh`, the first install; see the README.
- `mergelint update`, which installs a newer release in place of the running
  binary once its SHA-256 and its version hold; see
  [commands.md](commands.md).

The four targets are named in the workflow, in `install.sh` and in the code
of `mergelint update`; `cargo xtask rules` fails when one of them leaves a
target out.
