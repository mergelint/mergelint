---
name: mergelint
description: Use mergelint to check, record and judge a change on its way to main, in a repository that has a mergelint.toml at its root, or when the user asks to set mergelint up. There, use it before saying a change is done or ready, when opening or updating a pull request, when asked to verify or review someone else's pull request, and before merging anything.
license: MIT OR Apache-2.0
---

# mergelint

mergelint is a linter for changes. It reads how a change was verified (which
checks ran on which commit, who gave the verdict) and says whether that is
enough to merge. This is where to start. How to use it comes from the binary
installed, so it always matches the commands that are there.

1. Look for `mergelint.toml` at the root of the repository. If there is none,
   mergelint is not used here: do not run it and do not bring it up, unless
   the user asks to set it up.
2. Run `mergelint skill` and follow what it prints, from its first step. It is
   this skill in full, for the version installed; read it again after
   `mergelint update`.
3. If the command is missing, install it, or tell the user when you may not
   install software:

   ```sh
   gh release download --repo mergelint/mergelint --pattern install.sh --output - | sh
   ```

   It puts `mergelint` in `~/.local/bin`; once the repository is public,
   `curl -fsSL https://github.com/mergelint/mergelint/releases/latest/download/install.sh | sh`
   does the same.

In a repository that has a `mergelint.toml`, never say a change is done,
ready or mergeable on your own judgement. Ask mergelint and repeat what it
says.
