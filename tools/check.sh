#!/bin/bash
# What runs before every commit: rustfmt, the licences, the tests and clippy, with a short summary.
#
#   tools/check.sh                 the whole workspace
#   tools/check.sh --quick <crate> one crate's tests and clippy (rustfmt still checks all)
#   tools/check.sh --debug         the tests unoptimised with full debug info (tools/debug.toml),
#                                  as a debugger wants them
#   tools/check.sh --verbose       also print every step's own output as it runs, and how long
#                                  each step took (CI's `verbose` input; or CHECK_VERBOSE=1)
#
# The flags combine in any order. The test output goes to target/check/test.log, clippy's to
# target/check/clippy.log. Exits non-zero when anything failed.

cd "$(dirname "$0")/.." || exit 2

scope="--workspace"
what="workspace"
profile=""
verbose="${CHECK_VERBOSE:-}"
usage="usage: tools/check.sh [--debug] [--verbose] [--quick <crate>]"
while [ $# -gt 0 ]; do
    case "$1" in
    --debug) profile="--config tools/debug.toml" ;;
    --verbose) verbose=1 ;;
    --quick)
        if [ -z "$2" ]; then
            echo "$usage" >&2
            exit 2
        fi
        scope="-p $2"
        what="$2"
        shift
        ;;
    *)
        echo "$usage" >&2
        exit 2
        ;;
    esac
    shift
done

# run <log> <command...>: the command's output to the log, and to the screen when verbose.
# Its exit status is the command's, not tee's.
run() {
    local log="$1"
    shift
    if [ -n "$verbose" ]; then
        "$@" 2>&1 | tee "$log"
        return "${PIPESTATUS[0]}"
    fi
    "$@" >"$log" 2>&1
}

# took <start>: how long a step took, when verbose.
took() {
    [ -n "$verbose" ] && echo "-- took $((SECONDS - $1))s"
    return 0
}

logs=target/check
mkdir -p "$logs"
failed=0

# Loose object files once filled target/debug/deps until window tests timed out. Since
# cargo 1.100 they gather in target/debug/build instead.
files=$(find target/debug/deps target/debug/build -type f 2>/dev/null | wc -l | tr -d ' ')
if [ "$files" -gt 20000 ]; then
    echo "note: target/debug holds $files build files; clear them with"
    echo "      rm -rf target/debug/{deps,incremental,.fingerprint,build}"
    echo "      (never target/tmp)"
fi

echo "== rustfmt"
step=$SECONDS
if run "$logs/fmt.log" cargo fmt --all --check; then
    took $step
    echo "ok"
else
    grep '^Diff in' "$logs/fmt.log" | sed 's/^Diff in /needs formatting: /; s/:[0-9]*:$//' | sort -u
    echo "run: cargo fmt --all"
    failed=1
fi

echo "== licences"
# What comes into the build is held to deny.toml's licences and crates.io, and the About
# window's notices are those of Cargo.lock (tools/licences.sh).
step=$SECONDS
if ! cargo deny --version >/dev/null 2>&1; then
    echo "cargo-deny is not installed: cargo install --locked cargo-deny"
    failed=1
elif run "$logs/licences.log" cargo deny --color never check licenses sources; then
    took $step
    if tools/licences.sh --check; then
        echo "ok"
    else
        failed=1
    fi
else
    grep -E '^(error|warning)' "$logs/licences.log" | sort | uniq -c
    echo "the log is $logs/licences.log"
    failed=1
fi

echo "== tests ($what${profile:+, unoptimised})"
# shellcheck disable=SC2086
step=$SECONDS
run "$logs/test.log" cargo test $profile $scope --no-fail-fast
tests=$?
took $step
# A panic's message too (up to six lines): on CI the log is out of reach.
awk '/^test result: ok\./ { next }
     /panicked/ { print; m = 6; next }
     m > 0 && /^(note: |stack backtrace:|$|thread |test |---- )/ { m = 0 }
     m > 0 { print "    " $0; m--; next }
     /^test result|FAILED|^error/ { print }' "$logs/test.log"
awk '/^test result/ { for (i = 1; i < NF; i++) { if ($(i + 1) ~ /^passed/) p += $i; if ($(i + 1) ~ /^ignored/) g += $i } }
     END { printf "%d passed, %d ignored\n", p, g }' "$logs/test.log"
if [ "$tests" -ne 0 ]; then
    echo "tests failed (exit $tests); the log is $logs/test.log"
    failed=1
fi

echo "== clippy ($what)"
# shellcheck disable=SC2086
step=$SECONDS
run "$logs/clippy.log" cargo clippy $scope --all-targets --message-format=short
clippy=$?
took $step
grep -E '^[^ ]+:[0-9]+:[0-9]+: (warning|error)' "$logs/clippy.log"
count=$(grep -cE '^[^ ]+:[0-9]+:[0-9]+: (warning|error)' "$logs/clippy.log")
if [ "$clippy" -ne 0 ] && [ "$count" -eq 0 ]; then
    grep -E '^error' "$logs/clippy.log"
fi
echo "$count warnings or errors"
if [ "$clippy" -ne 0 ] || [ "$count" -ne 0 ]; then
    failed=1
fi

if [ "$failed" -ne 0 ]; then
    echo "== FAILED"
    exit 1
fi
echo "== all clean"
