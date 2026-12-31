---
name: upgrade
description: Upgrades what Power Llama depends on - Rust crates, Rust itself, GitHub Actions, the AppImage container and runtime - or adds and removes a dependency. Use for "mets à jour les dépendances", a security advisory, a new crate, or a build broken by a new version of Rust. For how installed players update themselves, use updater.
---

# Upgrading

One pull request for the small ones together, one for each crate that breaks something. Never in the pull
request of a feature, nor in the last days before a release.

## Crates

```bash
cargo update --dry-run --verbose   # what is new, and what stays behind
cargo update                       # compatible versions: Cargo.lock only
```

For a version that breaks: read its changelog between both versions first, then change `Cargo.toml`. Some go
together, and a comment in `Cargo.toml` says so:

| Crate | Follows |
| --- | --- |
| `fontique`, `icu_normalizer`, `winit` | `eframe` |
| `cpal` | `rodio` |
| `zbus` | `eframe`; and `ksni`, whose 0.4 needs another one |
| `objc2`, `objc2-app-kit` | `winit` and `tray-icon` |
| `wasmtime` | nobody: only multiples of 12 (48, 60...), which get fixes for two years. The same one in `code/check` of [power-llama/plugins](https://github.com/power-llama/plugins) |

`cargo tree -d` must not show new duplicates of large crates. The names of the decoders in
`[profile.dev.package...]` must still exist: cargo warns about those that do not.

## Rust

- `rust-version` in `Cargo.toml` is the oldest one that builds. The AppImage is built with that of AlmaLinux
  9, behind the latest one: never ask for more. `docker run --rm power-llama-appimage rustc --version` tells
  it, once the image was built again.
- The CI uses the latest stable: new warnings of clippy may appear without any change here. Correct them, in
  their own pull request.

## The rest

- GitHub Actions: the same version in `ci.yml`, `release.yml` and `.github/actions/`.
- Runtime of the AppImage: `RUNTIME_VERSION` and both checksums in the `Dockerfile`, and a folder
  `licenses/runtime-<version>` with the licenses of what this version contains. Download it from its official
  releases only, and compute the checksums yourself.

## A new dependency

First see whether the standard library, or a crate that is already in `Cargo.lock`, does it. Otherwise:

- a license that suits MIT: MIT, Apache 2.0, BSD, ISC, Zlib, MPL 2.0. No GPL. LGPL only in a library that
  users can replace: ask;
- in Rust: `cargo run` works at once, with nothing more to install than what the README says;
- alive, and used by others. If young, pin it and say why;
- `default-features = false`, with only what serves. Compare the size of the program before and after.

## Checks

1. Those of `contribute`.
2. `packaging/notices.py` for each system, as a crate may have lost its license file:

   ```bash
   for t in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc aarch64-apple-darwin; do python3 packaging/notices.py --target $t target/notices || break; done
   ```

3. What the crate does, for real: `eframe` or `winit`, all the windows with `try-app`; `rodio`, `cpal` or a
   decoder, playing, seeking and passing from one file to the next; `ureq` or `zip`, an update (skill
   `updater`).
4. A line in the changelog only if users see a difference.
