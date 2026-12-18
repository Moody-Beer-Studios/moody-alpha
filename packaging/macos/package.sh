#!/bin/bash
# Builds Moody for macOS as one app for Apple silicon and Intel, packed as a .dmg in dist/,
# and as a .app.tar.gz, the file Moody's updater downloads and puts in place of the app.
#
#   packaging/macos/package.sh
#
# With the signing secrets in the environment it is signed with the Developer ID, notarised
# by Apple and stapled, so that it opens without a warning; without them it is signed ad hoc
# and opens after a right-click → Open.
#
#   APPLE_CERTIFICATE           the Developer ID Application certificate and key, a .p12 in base64
#   APPLE_CERTIFICATE_PASSWORD  its password
#   APPLE_API_KEY               an App Store Connect API key, the .p8 in base64
#   APPLE_API_KEY_ID            its key id
#   APPLE_API_ISSUER            its issuer id
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(cargo metadata --no-deps --format-version 1 |
    python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "moody"))')
# As LSMinimumSystemVersion in Info.plist; Audio Workgroups need 11.
export MACOSX_DEPLOYMENT_TARGET=11.0
# The debug info goes into moody.dSYM beside each binary, not into the app: the release workflow
# sends it to Sentry, so that a crash report's backtrace has its files and lines.
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=packed

for target in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$target" >/dev/null
    cargo build --release --locked -p moody --target "$target"
done

work=target/package/macos
app="$work/Moody.app"
rm -rf "$work"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist
lipo -create -output "$app/Contents/MacOS/moody" \
    target/aarch64-apple-darwin/release/moody target/x86_64-apple-darwin/release/moody
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" >/dev/null
cp packaging/macos/Moody.icns "$app/Contents/Resources/"

dmg="dist/Moody-$version-macos-universal.dmg"
update="dist/Moody-$version-macos-universal.app.tar.gz"
# The app alone for the updater, without the ._ files of extended attributes.
make_update() {
    COPYFILE_DISABLE=1 tar -C "$work" -czf "$update" Moody.app
}
make_dmg() {
    local staging="$work/dmg"
    rm -rf "$staging" "$dmg"
    mkdir -p "$staging"
    cp -R "$app" "$staging/"
    ln -s /Applications "$staging/Applications"
    hdiutil create -quiet -volname "Moody $version" -srcfolder "$staging" -fs HFS+ -format UDZO -ov "$dmg"
}

if [ -z "${APPLE_CERTIFICATE:-}" ]; then
    echo "no APPLE_CERTIFICATE: signing ad hoc, not notarising"
    codesign --force --sign - "$app"
    make_update
    make_dmg
    ls -l "$dmg" "$update"
    exit 0
fi

# A keychain of its own for the certificate, gone when the script ends.
keychain="$PWD/$work/signing.keychain-db"
password=$(uuidgen)
cleanup() {
    security delete-keychain "$keychain" 2>/dev/null || true
    rm -f "$work/cert.p12" "$work/key.p8"
}
trap cleanup EXIT
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 3600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
printf '%s' "$APPLE_CERTIFICATE" | base64 --decode >"$work/cert.p12"
security import "$work/cert.p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
# codesign looks only in the search list: this keychain, then the user's own.
# shellcheck disable=SC2046
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')
identity=$(security find-identity -v -p codesigning "$keychain" | awk '/Developer ID Application/ { print $2; exit }')
if [ -z "$identity" ]; then
    echo "APPLE_CERTIFICATE holds no Developer ID Application identity" >&2
    exit 1
fi

printf '%s' "$APPLE_API_KEY" | base64 --decode >"$work/key.p8"
# Submits a file to Apple and waits; prints Apple's log and fails unless it was accepted.
notarise() {
    local out id status
    out=$(xcrun notarytool submit "$1" --key "$work/key.p8" --key-id "$APPLE_API_KEY_ID" \
        --issuer "$APPLE_API_ISSUER" --wait --timeout 30m --output-format json)
    id=$(printf '%s' "$out" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("id", ""))')
    status=$(printf '%s' "$out" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("status", ""))')
    echo "notarisation of $(basename "$1"): $status"
    if [ "$status" != "Accepted" ]; then
        [ -n "$id" ] && xcrun notarytool log "$id" --key "$work/key.p8" --key-id "$APPLE_API_KEY_ID" \
            --issuer "$APPLE_API_ISSUER" || true
        exit 1
    fi
}

# The app: hardened runtime, a secure timestamp, the entitlements a DAW needs. Notarised
# and stapled on its own first, so that it opens offline once copied out of the .dmg.
codesign --force --options runtime --timestamp --entitlements packaging/macos/entitlements.plist \
    --sign "$identity" "$app"
codesign --verify --strict --verbose=2 "$app"
ditto -c -k --keepParent "$app" "$work/Moody.zip"
notarise "$work/Moody.zip"
xcrun stapler staple "$app"
make_update

# The .dmg around it, signed, notarised and stapled as well.
make_dmg
codesign --force --timestamp --sign "$identity" "$dmg"
notarise "$dmg"
xcrun stapler staple "$dmg"

# What Gatekeeper will say on a user's Mac.
spctl --assess --type execute --verbose=2 "$app"
spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
xcrun stapler validate "$dmg"
ls -l "$dmg" "$update"
