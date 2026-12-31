---
name: translations
description: How to add, change or remove texts of the interface of Power Llama, and to add a language. Use whenever a text that users read changes ("ajoute un libellé", "traduis", "wrong plural"), and for work on src/i18n.rs or locales/.
---

# Texts

The source is `locales/en/main.ftl`, in [Fluent](https://projectfluent.org); names of countries are in
`countries.ftl`. French comes next, in the same change. A test refuses a key or a variable that is missing in
a language.

## A text

1. Add it to `en`, then to the same place in the others. The start of the key says where it is shown: `menu-`,
   `prefs-`, `display-` (in place of the title), `dialog-`, `info-`, `update-`, `error-`, or the name of its
   window.
2. Use `i18n.text("key")`, or `i18n.format("key", &[("name", value)])`.
3. The name of a setting is the same in the menu and in the preferences: use the same key.

A test looks for unknown keys in the code, but only for the prefixes listed in `the_code_only_uses_known_keys`
(`src/i18n.rs`). Add yours to this list when you create one. A key built from pieces is not seen: give it a
test of its own, as presets and genres have.

Remove the keys that nothing uses any more, in all languages.

## Writing them

- Short, no full stop at the end of a label, `...` when a window follows.
- No sentence cut in pieces, nor put together in the code: each language orders words in its own way. Plurals
  are for Fluent: `{ $count -> [one] ... *[other] ... }`.
- `display-` texts are drawn with the font of the skin: a few words. A font of the system
  draws the characters that it lacks, except those that need their neighbors, such as Arabic.
- French: a space before `:`, `;`, `?` and `!`, infinitives for commands (`Ouvrir`), `vous` for sentences, and
  the words that are already there: thème, liste de lecture, égaliseur, préréglage.
- Not translated: the texts drawn on skins, the motto of the splash screen, `--help`, and the names of
  programs.
- Files of the desktop have their own translations: `packaging/linux/power-llama.desktop` and
  `power-llama.xml`.

## A language

The other languages are in [power-llama/i18n](https://github.com/power-llama/i18n), one file for each: its README
says how to add one, and its `check.py` compares them with the English texts of `develop` here. Add them there,
not to `LANGUAGES`.

The program downloads the language that it needs (`src/translations.rs`) from the branch `main` there, and keeps
it in `translations`, next to the folder `languages` of the user, whose files win. A file whose SHA-256 is not that of
the list is replaced at the next launch, in all the versions after 0.9.1: a text there may be older or newer than
the program, and a key must keep its meaning and its variables. `closest` (`src/i18n.rs`)
chooses the file for a system, never in another script.

Look at the windows with it: copy the file to `target/try/home/.local/share/power-llama/languages/`, and set
`language` in the `config.toml` of `try-app`. Look for texts that are too long, and characters that the fonts
lack. Say in the pull request who read it, or
that nobody who speaks it did.

A change of the English texts here makes the check fail there, until its files follow: once it is merged into
`develop`, open a pull request there too, in all the languages.

French is in both places until #161: change both. #161 only leaves English here: update this skill with them.
