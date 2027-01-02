---
name: packaging
description: How the packages of Power Llama are built - AppImage, Windows .exe, macOS .zip - with their licenses, icons, file types, and the GitHub Actions workflows. Use for work in packaging/, .github/, build.rs or assets/, when a package does not build or start, or when the CI fails ("la CI est rouge", "construis l'AppImage"). To publish, use release.
---

# Packages

| System | Script | Result in `target/package/` |
| --- | --- | --- |
| Linux | `packaging/linux/appimage/package.sh` (needs Docker) | `power-llama-X.Y.Z-linux-<arch>.AppImage` |
| Windows | `packaging/windows/package.sh` (on Windows, Git Bash) | `...-windows-x86_64.exe`, and `...-licenses.zip` |
| macOS | `packaging/macos/package.sh` (on macOS) | `...-macos-<arch>.zip` |

Each one is for the architecture of the machine, and ends by starting the program with `--version`. The CI
runs the same scripts for each pull request and keeps the packages for 14 days:
`gh run download ID -n power-llama-linux-x86_64 -D target/ci`. Here, only the AppImage can be built.

## Do not break

- **The names.** Installed programs look for them: `package_name` (`src/update/install.rs`). A new name leaves
  them without updates.
- **What is inside**: the updater wants `Contents/MacOS/power-llama` in the `.zip`, and replaces a single file
  elsewhere.
- `POWER_LLAMA_RELEASE=1`, on Windows and macOS, is what lets a program update itself. Never set it for
  `cargo run`.
- **Old systems**: the container is AlmaLinux 9, for its old glibc (2.34); macOS 11, in the script and in
  `Info.plist`; the C library inside the `.exe`. Do not raise them without the owner.
- **No signature that costs money**, nor a secret that the owner must keep. The README explains how to accept
  the programs: keep these steps right.
- The size: compare with the last release. A few megabytes more need a reason in the pull request.

## Licenses

Every package has the texts of what it contains, and the build stops when one is missing.

- Rust: `packaging/notices.py`. It runs here for any system:
  `python3 packaging/notices.py --target x86_64-pc-windows-msvc target/notices`. When it complains, take the
  text from the repository of the crate, put it in `packaging/notices/`, and add it to `SUPPLEMENTS`.
- Libraries of the AppImage: `licences`, in `build.sh`. Its runtime: `licenses/runtime-<version>/`.
- Anything else (a sound bank, a picture) is not covered: add its license by hand. A font of `assets/fonts` needs its
  license beside it, `NAME-OFL.txt`, which `notices.py` copies.

## Types of files

`power-llama.desktop` and `power-llama.xml` on Linux, also read by `src/desktop/linux.rs`;
`src/desktop/windows.rs`; `Info.plist` for macOS. Each one also has the scheme of the links, `power-llama://`.

The icons of plugins and themes, in all their sizes and formats, are drawn by `assets/plugin.py` and `assets/poncho.py`: change
them there, and run them.

## Workflows

- `ci.yml` runs on pull requests (Linux x86_64 only), `develop` and `master` (all the machines), or by hand on
  a branch (all too); `release.yml` on tags. The steps to build are in the scripts,
  not in the YAML: they can then be run by hand. What both need goes in `.github/actions/`.
- Only `develop` saves the caches. Permissions stay `contents: read`, except for the job that publishes.
- A red CI: `gh pr checks N`, then `gh run view ID --log-failed`. Find the cause: do not run it again hoping
  for better, and do not remove the check. If it only fails on Windows or macOS, see `platforms`.
- `release.yml` is only tried by a release: when it changes, check that `ci.yml` does the same with the same
  script.
