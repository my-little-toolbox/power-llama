#!/bin/sh
# Prepares a version, tags it, gives its notes, or signs and publishes it. It never pushes. `master`
# and `develop` only change through pull requests.
#
#   packaging/release.sh X.Y.Z          on develop: commits the version on a branch release-X.Y.Z
#   packaging/release.sh --tag X.Y.Z    tags origin/master, once that branch is merged there
#   packaging/release.sh --notes X.Y.Z  prints what CHANGELOG.md says about it
#   packaging/release.sh --sign X.Y.Z   signs the draft made by release.yml, and publishes it
#   packaging/release.sh --new-key      makes the key that signs, once for all
#
# The key stays on the computer of who publishes, with a password, and never goes to GitHub: that is
# what protects the updates from a stolen account. Keep a copy of it elsewhere: without it, programs
# already installed can no longer be updated.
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

key=${POWER_LLAMA_KEY:-$HOME/.config/power-llama-release/key.pem}
# What the program checks with: see src/update/release.rs.
public=src/update/key.txt

if [ "${1-}" = --new-key ]; then
    [ ! -e "$key" ] || fail "$key exists."
    [ ! -s "$public" ] || fail "$public has a key: programs already installed only believe that one."
    mkdir -p "$(dirname -- "$key")"
    # Written elsewhere first: a wrong password leaves nothing.
    (umask 077 && openssl genpkey -algorithm ED25519 -aes-256-cbc -out "$key.part")
    echo "The password again, to read the key:"
    openssl pkey -in "$key.part" -pubout -outform DER -out "$key.pub"
    # The 32 last bytes are the key itself.
    tail -c 32 "$key.pub" | od -An -v -tx1 | tr -d ' \n' >"$public"
    echo >>"$public"
    rm "$key.pub"
    mv "$key.part" "$key"
    echo "Commit $public, and keep a copy of $key elsewhere."
    exit
fi

action=prepare
if [ "${1-}" = --tag ]; then action=tag; shift; fi
if [ "${1-}" = --sign ]; then action=sign; shift; fi
version=${1-}
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "Usage: $0 [--tag | --notes | --sign] X.Y.Z, or $0 --new-key"

if [ "$action" = sign ]; then
    [ -f "$key" ] || fail "No key in $key."
    [ -s "$public" ] || fail "$public has no key."
    [ "$(gh release view "v$version" --json isDraft --jq .isDraft)" = true ] ||
        fail "v$version is not a draft: it is already published."
    folder=$(mktemp -d)
    trap 'rm -rf "$folder"' EXIT
    gh release download "v$version" --dir "$folder" --pattern "power-llama-$version-*"
    (cd "$folder" && sha256sum -- "power-llama-$version-"* >SHA256SUMS)
    cat "$folder/SHA256SUMS"
    openssl pkeyutl -sign -rawin -inkey "$key" -in "$folder/SHA256SUMS" -out "$folder/SHA256SUMS.sig"
    # As the program does. The bytes before the key say that it is one (Ed25519).
    { printf '\060\052\060\005\006\003\053\145\160\003\041\000'
      for byte in $(fold -w 2 "$public"); do printf "\\$(printf %03o "0x$byte")"; done
    } >"$folder/public.der"
    openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$folder/public.der" \
        -in "$folder/SHA256SUMS" -sigfile "$folder/SHA256SUMS.sig" >/dev/null ||
        fail "$key is not the key of $public."
    gh release upload "v$version" --clobber "$folder/SHA256SUMS" "$folder/SHA256SUMS.sig"
    gh release edit "v$version" --draft=false
    exit
fi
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
