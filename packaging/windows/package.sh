#!/bin/bash
# Builds power-llama for Windows, for the architecture of this machine, in target/package:
#
#   power-llama-<version>-windows-<arch>.exe           the program, a single file
#   power-llama-<version>-windows-<arch>-licenses.zip  the licenses of what it contains
#
# Run it on Windows, in Git Bash. It needs Rust (MSVC) and Python 3.
set -euo pipefail
cd "$(dirname -- "$0")/../.."

# It replaces itself when it is updated: see src/update/install.rs.
export POWER_LLAMA_RELEASE=1
# Without the redistributable of Visual C++, which many computers do not have.
export RUSTFLAGS="-C target-feature=+crt-static"
cargo build --release --locked

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=$(rustc -vV | sed -n 's/^host: //p' | tr -d '\r')
name=power-llama-$version-windows-${target%%-*}
package=target/package
mkdir -p "$package"
cp target/release/power-llama.exe "$package/$name.exe"

rm -rf target/licenses
python packaging/notices.py --target "$target" target/licenses
cp LICENSE target/licenses/LICENSE
python -c 'import shutil, sys; shutil.make_archive(sys.argv[1], "zip", "target/licenses")' \
    "$package/$name-licenses"

# It starts, and knows its version.
shown=$("$package/$name.exe" --version | tr -d '\r')
[ "$shown" = "power-llama $version" ] || { echo "The program says: $shown" >&2; exit 1; }
echo "Package: $package/$name.exe"
