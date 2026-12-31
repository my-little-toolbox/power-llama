---
name: versioning
description: Which version number Power Llama takes next, and how CHANGELOG.md is written. Use when adding a line to the changelog, choosing between major, minor and patch, or preparing milestones ("quelle version ?", "mets à jour le changelog"). To publish, use release.
---

# Versions

`X.Y.Z` in `Cargo.toml` is the only place: the program, the packages, the tag `vX.Y.Z` and the updater follow.
Nobody edits it by hand: `packaging/release.sh` does.

## Choosing the number

Users do not see an interface for programs, but they have habits and files. From 1.0.0 on:

| | When |
| --- | --- |
| **major** | something that worked stops: a system or a format no longer supported, an option of the command line removed or changed, settings or playlists that are lost, an update that cannot be automatic |
| **minor** | something new, or that works in another way |
| **patch** | only corrections |

Look at all of `[Unreleased]`: the highest one wins. Before 1.0.0, the number of the milestone decides.
Propose the number and why; the owner chooses.

Before an important version, betas, `X.Y.Z-beta1` to `-beta9`, then release candidates, `-rc1` to `-rc9`, when the owner
asks for them. They are prereleases on GitHub: only the players that are in one, or that chose to receive them in the
preferences, install the next one, then the final version.

The final version takes back what they said: gather their sections in a single `## [X.Y.Z]`, as most people never
saw them.

## CHANGELOG.md

Each pull request that users can notice adds its lines to `[Unreleased]`, at the end. Nothing for tests, the
CI, or a rewriting that changes nothing. A bug that was never published is not a change.

- What is different for the user, not in the code: `The menu no longer opens behind the player`, not
  `Fix z-order in menu.rs`.
- One line for a subject, with keys and menus between backquotes, and the system when it is only one:
  `macOS: ...`.
- Say what they must do, if anything, and what is not possible: `not on Wayland`.
- 110 columns, two spaces before the lines that follow. No subtitles (`Added`, `Fixed`): the lists are short.

These lines are shown on the page of the release, where `release.sh --notes` joins those that were cut.
Published sections are not rewritten, except to correct a mistake.

## Milestones

One for each version, `vX.Y.0 - Subject`; `Later` for the rest. An issue that will not be ready moves to
another one, with the agreement of the owner. It does not stay in a published version.
