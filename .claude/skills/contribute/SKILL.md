---
name: contribute
description: The path of a change in Power Llama, from the GitHub issue to the pull request - issue, branch, checks, tests, commit, changelog, pull request, labels. Use when starting work on an issue or a milestone, before any commit, push or pull request, and to run the checks ("on attaque l'issue 157", "commit", "ouvre la PR").
---

# From an issue to a pull request

One issue, one branch, one pull request. Never one for a whole milestone: the owner follows the progress issue
by issue.

1. **Issue.** Read it whole, with its comments: `gh issue view N --comments`. A change without one, even a bug
   found while talking, needs one first. Its choices that are still open are for the owner: ask, with a
   recommendation.
2. **Branch**, from an up-to-date `develop`:
   `git fetch && git switch --no-track -c a-few-words origin/develop`.
3. **Work**, with the skill of the subject: `ui`, `skin-rendering`, `backend`, `platforms`, `translations`,
   `updater`, `packaging`.
4. **Tests** for the logic, next to the code. A bug gets a test that failed before the fix.
5. **Look** at what can be seen, with `try-app`.
6. **Texts**: `CHANGELOG.md` (skill `versioning`), and the README when users would look for it there
   (`documentation`).
7. **Checks**: the three must pass, without `#[allow]` to silence them.

   ```bash
   cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
   ```

8. **Read the whole diff again** as someone else would: what the issue did not ask for goes out.

## Commit

In English, a title that says what it does for users, as an order: `Keep bookmarks of files and addresses`. No
prefix, no number of an issue. A body only if the reason cannot be seen in the diff. `git add` the files by
name.

## Pull request

To `develop`. Title: that of the commit. Body:

```markdown
Closes #N

- What changes, for users first, then the choices that a reader would wonder about.

Checked in Xvfb: ...

**Not checked**: macOS, a real Wayland desktop.
```

- One line for each paragraph and each item of a list, however long, in issues, pull requests and their comments: GitHub
  shows each cut there. Files of the repository are still cut to stay readable.
- Repeat the keyword for each issue: `Closes #1, closes #2`. `develop` is the default branch: the merge closes
  them.
- An issue that is only partly done stays open: `Part of #N`, and tick what is done in it.
- When it needs another one that is not merged, start from its branch, and say it first:
  `Stacked on #M: merge that one first.`
- Put the label `awaiting merge` on the issue once the pull request is open, and remove it after the merge.
- Wait for the CI. It only checks pull requests on Linux x86_64: when the change touches ARM, Windows or macOS,
  also run `gh workflow run ci.yml --ref BRANCH`, which uses all the machines.

## Changes in several repositories

The program is one of several: [i18n](https://github.com/power-llama/i18n) has its translations,
[plugins](https://github.com/power-llama/plugins) what is added on demand, [skins](https://github.com/power-llama/skins) the
official skins, and [power-llama.github.io](https://github.com/power-llama/power-llama.github.io) the website. In these, work
goes straight to `main`, through a pull request, and **a merge publishes at once**.

Each one gets its own pull request, which names the issue here (`power-llama/power-llama#N`), and says when to merge it: the
program, then the translations, then the plugin. The website waits for the version (skill `release`).

## Not without the owner

Commit, push, issues and pull requests: when they asked for it, which "do issue N" does. Merging is theirs,
unless they say otherwise for this one. `master` and `develop` only change through pull requests: never push
to them.
