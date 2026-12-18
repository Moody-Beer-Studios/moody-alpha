#!/bin/bash
# Builds Moody for Windows (x64) and packs it in dist/ as an installer and a portable .zip.
#
#   packaging/windows/package.sh      (in Git Bash; the installer needs Inno Setup 6)
#
# Not signed: Windows' SmartScreen warns until the app has a reputation either way, and a
# certificate can be added here later (docs/RELEASING.md).
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(cargo metadata --no-deps --format-version 1 |
    python -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "moody"))')

# The C runtime linked in, so that no Visual C++ redistributable needs installing. Only the
# target's code is built with it (--target): build scripts run as usual.
target=x86_64-pc-windows-msvc
RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked -p moody --target "$target"
mkdir -p dist

# The portable .zip: the program in a folder of the release's name.
name="Moody-$version-windows-x64"
staging="target/package/windows/$name"
rm -rf target/package/windows
mkdir -p "$staging"
cp "target/$target/release/moody.exe" "$staging/"
(cd target/package/windows && 7z a -tzip -bso0 "../../../dist/$name.zip" "$name")

# The installer. Git Bash would take /DVersion for a path and rewrite it.
iscc=$(command -v iscc || echo "/c/Program Files (x86)/Inno Setup 6/ISCC.exe")
MSYS2_ARG_CONV_EXCL='*' "$iscc" /Q "/DVersion=$version" packaging/windows/moody.iss

ls -l "dist/$name.zip" "dist/$name-setup.exe"
