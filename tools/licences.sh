#!/bin/bash
# The notices of every crate Moody ships, for the About window: what each one's licence asks
# to go with Moody. cargo-about reads them from the crates themselves (tools/about.toml says
# which licence of a crate is taken, tools/about.hbs the format) into
# crates/moody-ui/about/notices.txt, which the window holds.
#
#   tools/licences.sh           writes it (about half a minute: every licence text is read)
#   tools/licences.sh --check   says whether it is current, at once: its first line is the
#                               hash of what it was made from (Cargo.lock and the two files)
#
# Needs cargo-about: cargo install --locked cargo-about --features cli

cd "$(dirname "$0")/.." || exit 2
out=crates/moody-ui/about/notices.txt

# The hash of what the notices are made from, line ends left out: a checkout on Windows
# may have them as CRLF.
made_from() {
    local sum
    if command -v sha256sum >/dev/null; then sum=sha256sum; else sum="shasum -a 256"; fi
    cat Cargo.lock tools/about.toml tools/about.hbs | tr -d '\r' | $sum | cut -d' ' -f1
}

if [ "$1" = "--check" ]; then
    if [ "$(head -1 "$out" 2>/dev/null | tr -d '\r')" = "@made $(made_from)" ]; then
        exit 0
    fi
    echo "the notices are not those of Cargo.lock: run tools/licences.sh"
    exit 1
fi
if [ $# -ne 0 ]; then
    echo "usage: tools/licences.sh [--check]" >&2
    exit 2
fi

if ! cargo about --version >/dev/null 2>&1; then
    echo "cargo-about is not installed: cargo install --locked cargo-about --features cli" >&2
    exit 1
fi
# cargo-about reads the crates offline, every target's: download any it lacks first (a new
# dependency, or one only another platform uses), or it stops at "--offline was specified".
if ! cargo fetch --locked; then
    exit 1
fi
tmp=$(mktemp)
if ! cargo about generate --offline --locked --fail -c tools/about.toml tools/about.hbs -o "$tmp"; then
    rm -f "$tmp"
    exit 1
fi
mkdir -p "$(dirname "$out")"
{
    echo "@made $(made_from)"
    echo "@note Written by tools/licences.sh from Cargo.lock: do not edit."
    # Some crates ship their licence with CRLF line ends: one kind in the file.
    tr -d '\r' <"$tmp"
} >"$out"
rm -f "$tmp"
echo "wrote $out: $(grep -c '^@crate' "$out") crates, $(grep -c '^@licence' "$out") licence texts"
