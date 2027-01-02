#!/bin/bash
# Builds "Power Llama.app" for macOS, for the architecture of this machine, and packs it in
# target/package/power-llama-<version>-macos-<arch>.zip.
#
# Run it on macOS. It needs Rust, the command line tools of Xcode, and Python 3.
set -euo pipefail
cd "$(dirname -- "$0")/../.."

# It replaces itself when it is updated: see src/update/install.rs.
export POWER_LLAMA_RELEASE=1
# That of Info.plist.
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --locked

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=$(rustc -vV | sed -n 's/^host: //p')
work=target/macos
app="$work/Power Llama.app"
rm -rf "$work"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" target/package

cp target/release/power-llama "$app/Contents/MacOS/power-llama"
# macOS only takes numbers.
sed "s/<string>VERSION</<string>${version%%-*}</" packaging/macos/Info.plist >"$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"

icons=$work/power-llama.iconset
mkdir "$icons"
for size in 16 32 128; do
    sips -z $size $size assets/power-llama.png --out "$icons/icon_${size}x$size.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double assets/power-llama.png --out "$icons/icon_${size}x$size@2x.png" >/dev/null
done
cp assets/power-llama.png "$icons/icon_256x256.png"
iconutil -c icns -o "$app/Contents/Resources/power-llama.icns" "$icons"
cp assets/plugin.icns assets/poncho.icns "$app/Contents/Resources/"

python3 packaging/notices.py --target "$target" "$app/Contents/Resources/licenses"
cp LICENSE "$app/Contents/Resources/licenses/LICENSE"

# Without an account of Apple, a signature that names nobody: Macs with an ARM processor demand one.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

package=$PWD/target/package/power-llama-$version-macos-${target%%-*}.zip
rm -f "$package"
ditto -c -k --norsrc --keepParent "$app" "$package"

# What is in the package starts, and knows its version.
ditto -x -k "$package" "$work/check"
codesign --verify --strict "$work/check/Power Llama.app"
shown=$("$work/check/Power Llama.app/Contents/MacOS/power-llama" --version)
[ "$shown" = "power-llama $version" ] || { echo "The program says: $shown" >&2; exit 1; }
echo "Package: ${package#"$PWD/"}"
