#!/bin/sh
# Prepares a version, tags it, or gives its notes. It never pushes. `master` and `develop` only
# change through pull requests.
#
#   packaging/release.sh X.Y.Z          on develop: commits the version on a branch release-X.Y.Z
#   packaging/release.sh --tag X.Y.Z    tags origin/master, once that branch is merged there
#   packaging/release.sh --notes X.Y.Z  prints what CHANGELOG.md says about it
#
# Test versions are X.Y.Z-betaN, then X.Y.Z-rcN, from 1 to 9: beta10 would come before beta2 for the program. Only the
# players that are in one, or that asked for them, get them.
set -eu
cd "$(dirname -- "$0")/.."

fail() { echo "$1" >&2; exit 1; }

# Joins the lines that CHANGELOG.md cuts to stay readable: GitHub would show each cut on the page of the release.
# Lists, titles, tables, quotes and blocks of code keep their lines.
whole_lines() {
    awk '
        /^ *```/ { code = !code; alone = 1 }
        !alone && !code && open && /[^ ]/ && !/^ *([-*+] |[0-9]+\. |#|\||>)/ { sub(/^ +/, ""); printf " %s", $0; next }
        { if (NR > 1) print ""; printf "%s", $0; open = /[^ ]/ && !/^ *(#|\|)/ && !alone && !code; alone = 0 }
        END { if (NR) print "" }'
}

if [ "${1-}" = --notes ]; then
    notes=$(awk -v title="## [$2]" '
        index($0, title) == 1 { found = 1; next }
        /^## \[/ { found = 0 }
        found' CHANGELOG.md | whole_lines)
    [ -n "$notes" ] || fail "CHANGELOG.md says nothing about $2."
    printf '%s\n' "$notes"
    exit
fi

action=prepare
if [ "${1-}" = --tag ]; then action=tag; shift; fi
version=${1-}
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-(beta|rc)[1-9])?$' || fail "Usage: $0 [--tag | --notes] X.Y.Z[-betaN|-rcN]"
git fetch --quiet --tags origin
if git rev-parse -q --verify "refs/tags/v$version" >/dev/null; then fail "v$version exists."; fi

if [ "$action" = tag ]; then
    merged=$(git show origin/master:Cargo.toml | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
    [ "$merged" = "$version" ] || fail "origin/master is still at $merged: merge release-$version first."
    git tag -a "v$version" -m "Power Llama v$version" origin/master
    echo "v$version is ready: git push origin v$version"
    exit
fi

[ -z "$(git status --porcelain)" ] || fail "Commit your changes first."
[ "$(git branch --show-current)" = develop ] || fail "Versions are prepared on develop."
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/develop)" ] || fail "develop is not the one of origin."
branch=release-$version
if git rev-parse -q --verify "refs/heads/$branch" >/dev/null; then fail "The branch $branch exists."; fi

if ! grep -qF "## [$version]" CHANGELOG.md; then
    grep -q '^## \[Unreleased\]' CHANGELOG.md || fail "No [Unreleased] section in CHANGELOG.md."
    sed -i.bak "s/^## \[Unreleased\].*/## [Unreleased]\n\n## [$version] - $(date +%Y-%m-%d)/" CHANGELOG.md
    rm CHANGELOG.md.bak
fi
sed -i.bak "s/^version = \".*\"/version = \"$version\"/" Cargo.toml
rm Cargo.toml.bak
cargo update --quiet --offline --package power-llama
"$0" --notes "$version" >/dev/null || { git checkout -q CHANGELOG.md Cargo.toml Cargo.lock; exit 1; }

git switch --quiet --create "$branch"
git diff --quiet || git commit -qam "Power Llama, version $version"
echo "Version $version is ready: git push -u origin $branch, then a pull request to master"
