#!/usr/bin/env bash
# Makes the key pair that signs Moody's updates. Once: every copy of Moody out there checks its
# updates against the public half, so a new key means a release that people install by hand.
#
#   tools/update-key.sh [PRIVATE.pk8]
#
# Writes the public half into crates/moody-update/src/key.hex (commit it), the private half to
# PRIVATE.pk8 (~/moody-update-key.pk8 by default), and says how it becomes the release
# workflow's secret. Keep the private half in a password manager, then delete the file.
set -euo pipefail
cd "$(dirname "$0")/.."

private=${1:-$HOME/moody-update-key.pk8}
public=crates/moody-update/src/key.hex
if [ -s "$public" ]; then
    echo "$public holds a key already: a key is made once (docs/RELEASING.md)" >&2
    exit 1
fi
cargo run --release --quiet -p moody-update --bin moody-sign -- key "$private" >"$public"
echo "The public key is in $public: commit it."
echo "The private key is $private. Make it the secret of the public repository, where releases are built:"
echo
echo "  base64 <\"$private\" | gh secret set UPDATE_SIGNING_KEY -R Moody-Beer-Studios/moody"
echo
echo "then keep it in your password manager and delete the file."
