#!/bin/sh
# Writes docs/design/pointer-gestures.html from the table of gestures the window goes by
# (crates/moody-ui/src/gestures): runs the window tests to learn which lines they run,
# then writes the page. The comment at its top is kept: after publishing the page to the
# artifact it is an export of, put the new version and date there (see CLAUDE.md).
#
#   tools/gestures.sh          the page, and what to publish in target/tmp/gestures/
set -eu
cd "$(dirname "$0")/.."
out=target/tmp/gestures
mkdir -p "$out"
rm -f "$out/seen.txt"
echo "== the window tests, noting the lines they run"
MOODY_GESTURES_SEEN="$PWD/$out/seen.txt" cargo test -q -p moody-ui --test it >"$out/test.log" 2>&1 || {
    echo "tests failed; the log is $out/test.log"
    exit 1
}
echo "== the page"
page=docs/design/pointer-gestures.html
cargo run -q -p moody-ui --example gestures -- "$page" "$out/seen.txt" "$out/page.html"
cp "$out/page.html" "$page"
# What the artifact is published from: the page without the export's comment.
sed -n '/^<meta charset/,$p' "$page" >"$out/artifact.html"
echo "wrote $page; publish $out/artifact.html to the artifact"
