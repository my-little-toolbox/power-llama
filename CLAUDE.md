@AGENTS.md

## Claude Code

- Load the skill of the subject before the first change, and `contribute` before the first commit. Most work
  needs two or three: `ui`, `translations` and `try-app` for a new setting.
- Look at the interface with `try-app` before saying that a change of it is done, and show the picture
  to the owner.
- Files for a moment go in `target/`, which Git ignores: never at the root, nor in `docs/`.
- `release` only when the owner asks to publish.
