#!/bin/sh
# Prepares a version, or gives its notes.
#
#   packaging/release.sh X.Y.Z          changes the version, commits and tags it (without pushing)
#   packaging/release.sh --notes X.Y.Z  prints what CHANGELOG.md says about it
set -eu
cd "$(dirname -- "$0")/.."

fail() { echo "$1" >&2; exit 1; }

if [ "${1-}" = --notes ]; then
    notes=$(awk -v title="## [$2]" '
        index($0, title) == 1 { found = 1; next }
        /^## \[/ { found = 0 }
        found' CHANGELOG.md)
    [ -n "$notes" ] || fail "CHANGELOG.md says nothing about $2."
    printf '%s\n' "$notes"
    exit
fi

version=${1-}
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "Usage: $0 [--notes] X.Y.Z"
[ -z "$(git status --porcelain)" ] || fail "Commit your changes first."
[ "$(git branch --show-current)" = master ] || fail "Versions are made on master."
if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then fail "v$version exists."; fi

if ! grep -qF "## [$version]" CHANGELOG.md; then
    grep -q '^## \[Unreleased\]' CHANGELOG.md || fail "No [Unreleased] section in CHANGELOG.md."
    sed -i.bak "s/^## \[Unreleased\].*/## [Unreleased]\n\n## [$version] - $(date +%Y-%m-%d)/" CHANGELOG.md
    rm CHANGELOG.md.bak
fi
sed -i.bak "s/^version = \".*\"/version = \"$version\"/" Cargo.toml
rm Cargo.toml.bak
cargo update --quiet --offline --package power-llama
"$0" --notes "$version" >/dev/null || { git checkout -q CHANGELOG.md Cargo.toml Cargo.lock; exit 1; }

git diff --quiet || git commit -qam "Power Llama, version $version"
git tag -a "v$version" -m "Power Llama v$version"
echo "Version $version is ready: git push --follow-tags"
