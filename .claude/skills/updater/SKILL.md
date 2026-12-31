---
name: updater
description: How installed copies of Power Llama find, check and install new versions, and how to try a real update. Use for work in src/update or src/app/splash.rs, for downloads of translations or plugins at startup, for moving the repository (issue 157), or when an update fails ("la mise à jour ne marche pas").
---

# Updates of installed players

A mistake here is the worst one: players that can no longer update stay so, and nobody can reach them. **The
code that decides is that of the version already installed**, not the new one.

## How it works

1. The splash screen (`src/app/splash.rs`) starts `Updater::check`. The player starts after 10 seconds without
   news.
2. `release.rs` asks GitHub for the latest release, compares the versions, and takes the file called
   `package_name`, only if its address starts with that of the API of the repository, and if GitHub gives its
   SHA-256.
3. `install.rs` receives it in memory, checks size and SHA-256, writes it next to the program, and renames it:
   an error leaves the old one.
4. The program restarts. `just_restarted` prevents loops.

`program()` tells what can be replaced: `None` for what `cargo` built, which never updates.

## Rules

- Keep: `https` only, the check of the address, the size and the SHA-256, the renaming at the end, limits of
  time and size.
- The same for anything else that is downloaded at startup (translations, plugins), with `files.rs`: checked before it is used, the
  old one kept after an error, all at the same time within the same limit, and the player starts without a
  network.
- Names of packages, tags `vX.Y.Z` and the address of the repository are promises to installed versions. To
  change one: first publish a version that accepts both, wait, then change.
- No key for the owner to keep: signed updates were refused for this reason. Do not propose them again.
- Nothing about the user in the requests.

## Plugins

`Plugins::update` (`src/plugins/mod.rs`) runs beside the update of the program: the catalog, then each installed plugin
that has a newer version for this `INTERFACE`. To try it before a merge in the repository of the plugins, build once
with `SOURCE` on a branch there, put an older package in `target/try/home/.local/share/power-llama/plugins/ID.llama`,
and set `auto_update_plugins = true`. Never commit this address.

## Moving the repository

#157 has the steps. `REPOSITORY` and `API` (`release.rs`) refuse packages from elsewhere.
`git grep my-little-toolbox` finds the other places. The version that accepts both addresses comes out
**before** the move.

## Trying a real update

Tests (`cargo test update::`) cover versions, addresses, damaged files and replacement. They do not replace a
real one, which is needed when this folder, the packages or their names change:

1. in a separate worktree in `target/`, lower the version in `Cargo.toml` below the latest release,
   `cargo update --offline --package power-llama`, and build the AppImage. Never commit this;
2. copy it to `target/try/`, set `auto_update = true` in the `config.toml` of `try-app`, and start it there:
   `TRY=FILE try.sh start`. Never with the `HOME` of the user: it writes in their applications menu;
3. it must download, restart, and `FILE --version` must give the new one. Then stop it, set
   `auto_update = false` again, and remove the worktree.

This tries the new code towards the published version. For the opposite, which is what users will live, start
the AppImage of the last release after publication.

Windows and macOS follow other paths in `install.rs`: say when they were not tried.
