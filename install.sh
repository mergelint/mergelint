#!/bin/sh
# Installs mergelint from its GitHub releases. Run it as
#   curl -fsSL https://github.com/mergelint/mergelint/releases/latest/download/install.sh | sh
# It downloads with curl, and through the GitHub CLI when curl cannot, as for
# a private repository named in MERGELINT_RELEASES.
# MERGELINT_VERSION picks a release, such as v0.2.0, instead of the newest;
# MERGELINT_INSTALL_DIR the folder, $HOME/.local/bin when unset;
# MERGELINT_RELEASES the repository, mergelint/mergelint when unset.
set -eu

repository="${MERGELINT_RELEASES:-mergelint/mergelint}"
version="${MERGELINT_VERSION:-}"
folder="${MERGELINT_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*" >&2; }
fail() { say "mergelint install: $*"; exit 1; }

case "$(uname -s) $(uname -m)" in
  "Darwin arm64") target=aarch64-apple-darwin ;;
  "Darwin x86_64") target=x86_64-apple-darwin ;;
  "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux-musl ;;
  "Linux x86_64" | "Linux amd64") target=x86_64-unknown-linux-musl ;;
  *) fail "no release is built for $(uname -s) on $(uname -m); build it with cargo install --git https://github.com/$repository mergelint-cli" ;;
esac
binary="mergelint-$target"

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT INT TERM

if [ -n "$version" ]; then
  base="https://github.com/$repository/releases/download/$version"
else
  base="https://github.com/$repository/releases/latest/download"
fi

fetched() {
  command -v curl >/dev/null 2>&1 || return 1
  for file in "$binary" SHA256SUMS; do
    curl -fsSL --retry 3 -o "$scratch/$file" "$base/$file" || return 1
  done
}

if fetched; then
  :
elif command -v gh >/dev/null 2>&1; then
  if [ -n "$version" ]; then
    gh release download "$version" --repo "$repository" --pattern "$binary" --pattern SHA256SUMS --dir "$scratch" --clobber ||
      fail "neither curl nor the GitHub CLI could download $binary of $version from $repository"
  else
    gh release download --repo "$repository" --pattern "$binary" --pattern SHA256SUMS --dir "$scratch" --clobber ||
      fail "neither curl nor the GitHub CLI could download $binary from $repository; for a private repository, log the GitHub CLI in or set GH_TOKEN"
  fi
elif command -v curl >/dev/null 2>&1; then
  fail "curl could not download $binary from $base, and the GitHub CLI (gh) is not installed"
else
  fail "neither curl nor the GitHub CLI (gh) is installed"
fi

expected="$(awk -v name="$binary" '$2 == name || $2 == "*" name { print $1 }' "$scratch/SHA256SUMS")"
[ -n "$expected" ] || fail "SHA256SUMS gives no checksum for $binary"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$scratch/$binary" | awk '{ print $1 }')"
elif command -v shasum >/dev/null 2>&1; then
  actual="$(shasum -a 256 "$scratch/$binary" | awk '{ print $1 }')"
else
  fail "neither sha256sum nor shasum is installed, so the download cannot be checked"
fi
[ "$actual" = "$expected" ] || fail "the SHA-256 of $binary is $actual, not $expected as SHA256SUMS says; nothing was installed"

chmod 755 "$scratch/$binary"
said="$("$scratch/$binary" --version)" || fail "the downloaded $binary does not run here"
mkdir -p "$folder"
mv "$scratch/$binary" "$folder/mergelint"
say "installed $said at $folder/mergelint"
say "the skill that teaches an agent its commands: $folder/mergelint skill"
case ":$PATH:" in
  *":$folder:"*) ;;
  *) say "$folder is not on your PATH; add it, for example: export PATH=\"$folder:\$PATH\"" ;;
esac
