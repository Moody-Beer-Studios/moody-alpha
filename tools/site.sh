#!/usr/bin/env bash
# Takes the pictures in site/img and writes the generated part of site/docs/keys.html, from the
# app itself (crates/moody-ui/tests/it/site.rs). The rest of site/ is plain HTML, edited by hand.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test -p moody-ui --test it site:: -- --ignored --test-threads 1
