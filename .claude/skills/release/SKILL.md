---
name: release
description: Publishes a version of Power Llama - preparation, pull requests to master and develop, tag, packages, checks after publication, and what to do when it goes wrong. Use only when the owner asks to release, publish or deploy ("on publie la 1.0", "déploie", "fais la release").
---

# Publishing

**A release reaches every installed player at its next launch, by itself.** It cannot be taken back. Each
push, merge and tag below needs the agreement of the owner, for this version.

## Before

- The milestone has no open issue left, and no pull request waits: `gh pr list`.
- The CI of `develop` is green on all machines: `gh run list --branch develop --limit 3`.
- `[Unreleased]` says everything: compare with `git log --first-parent vPREVIOUS..origin/develop`. The number
  follows `versioning`.
- The README is right for this version.
- The AppImage from the CI, or from `packaging/linux/appimage/package.sh`, starts and plays.
- If `src/update/`, the packages or their names changed: a real update was tried (skill `updater`).

## Steps

1. On an up-to-date `develop`:

   ```bash
   packaging/release.sh X.Y.Z
   git push -u origin release-X.Y.Z
   ```

2. A pull request from this branch to `master`, `Power Llama, version X.Y.Z`, with the lines of the changelog:
   `packaging/release.sh --notes X.Y.Z`. No issue for this one. Wait for the CI, then a **merge commit**:
   `gh pr merge N --merge`, never a squash.
3. The tag, on `origin/master`:

   ```bash
   packaging/release.sh --tag X.Y.Z
   git push origin vX.Y.Z
   ```

4. A second pull request from the same branch to `develop`, `Bring version X.Y.Z back to develop`, merged the
   same way.

A commit made on the release branch must reach both: finish it before the first merge.

## After

The tag starts `release.yml`. Follow it: `gh run watch`. Then:

- `gh release view vX.Y.Z` has six files: two `.AppImage`, two `.zip` for macOS, the `.exe` and its
  `-licenses.zip`;
- it is the latest: `gh api repos/{owner}/{repo}/releases/latest --jq .tag_name`;
- the AppImage from the release starts with `--version`, and the version before updates itself to it;
- close the milestone, and remove the labels `awaiting merge` that are left.

## When it goes wrong

- **A job fails for a reason that is not ours** (network, machine): run it again, `gh run rerun ID --failed`.
- **The build is broken, and nothing is published yet**: correct it through `develop`, and publish the next
  patch. Do not move a tag that was pushed.
- **A published version is bad**: the only remedy is a patch, soon. Deleting the release only stops those who
  did not update yet: propose it if the version loses data or does not start, and let the owner decide. If it
  does not start, it cannot update itself: say in the README and the release how to download it again.
- **An urgent correction while `develop` has unfinished work**: `release.sh` only starts from `develop`. Ask
  the owner whether to finish, take out, or publish that work.
