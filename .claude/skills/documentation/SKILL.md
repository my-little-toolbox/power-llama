---
name: documentation
description: How to write and keep right the documentation of Power Llama - README.md, docs/, AGENTS.md, the skills, comments, the screenshot, the website. Use when a change makes a page wrong, when asked to document something, or to review the documentation ("mets à jour la doc", "documente les raccourcis").
---

# Documentation

| Where | For whom |
| --- | --- |
| `README.md` | who installs and uses it |
| `CHANGELOG.md` | who updates (skill `versioning`) |
| `AGENTS.md` | who changes the code: what is true everywhere, in few words, as it is always read |
| `.claude/skills/` | how to do one kind of work, read only then |
| `docs/` | studies, with their date: they tell why a choice was made, and are not kept up to date |
| `design/` | mockups and drafts of what is being made: removed, or moved to `docs/`, once it is done |
| `//!` and `///` | why, in the code |

Say each thing once, and link to it. What is left to do goes in issues, not in files.

## Style

English, simple words, short sentences, present tense: many readers do not speak it natively. Say what one can
do, then what does not work, plainly. No advertising, no emoji, no badge. Lines of about 110 columns.

Name Winamp only to say which skins are supported, or that the project is not affiliated with it.

## Never write what you did not check

- A key: `src/app/input.rs`. A menu or a setting: its text in `locales/en/main.ftl`. An option: `--help` in
  `src/main.rs`.
- A path or a name of a package: the code that makes it. A command: run it.
- What a system does: say it only if it was tried there.

## Which change touches what

| Change | Also |
| --- | --- |
| a key | table of keys of the README |
| an option of the command line | table of the README, `HELP` in `src/main.rs` |
| a limit that disappears, or appears | `Status`, in the README |
| something sent to or taken from the Internet | the README says what, and to whom |
| a file written on the computer of the user | the README says where |
| a folder or a rule of the code | `AGENTS.md` |
| a way of working | the skill |
| what the website says or shows: a key, a menu, a window, a format, a limit | its manual, see [Website](#website) |

## Screenshot

`docs/screenshot.png` shows the three windows with the default skin. Take it with `try-app`, in English, with
titles made up for it: no real music, nor files of the user. Crop it to the windows.

## Comments

Only what the code cannot say: the reason, a unit, a trap, where a constant comes from. Those of a field
complete its name: `/// In seconds.` None that tells what the line does, nor what the code was before.

## Skills

A skill that was wrong or incomplete is corrected in the same pull request as the work that showed it. Names
of files and functions must exist: check them. If one grows beyond 100 lines, cut it.

## Website

<https://power-llama.github.io/>, made with Hugo in
[power-llama/power-llama.github.io](https://github.com/power-llama/power-llama.github.io). Its README says how to change it, and
how a script takes the pictures of the manual in every language.

- The manual describes the published version: change it when a version comes out, not when a pull request is merged.
- The English pages come first, then the five others. `tools/translations.py` compares them, and the names of the buttons
  with those of the program.
- It takes the last release and the list of the plugins by itself, each night. To publish them at once:
  `gh workflow run site.yml -R power-llama/power-llama.github.io`.
