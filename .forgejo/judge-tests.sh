#!/usr/bin/env bash
# Passes a test run only if the tests that failed or skipped are exactly those
# in cannot-pass-here.txt. Names all of them.
#
# Usage: judge-tests.sh <log of `bun run test`> <its exit status>
set -euo pipefail
export LC_ALL=C

log=$1
status=$2
list="$(dirname "$0")/cannot-pass-here.txt"

# Prints "target test" for each test that failed, or returned early.
not_passed() {
	awk '
		/^ +Running .*\/deps\// { target = $0; sub(/.*\/deps\//, "", target); sub(/-[0-9a-f]+\)$/, "", target) }
		/^test [^ ]+ \.\.\./ { test = $2 }
		/skipped: |skipping: |— skipping / { print target, test }
		/^failures:$/ { listing = 1 }
		/^test result:/ { listing = 0 }
		listing && /^    [^ ]+$/ { print target, $1 }
	' "$log" | sort -u
}

stop() {
	echo "RESULT: failed. $1"
	exit 1
}

echo "NOT COVERED by the scripts: lint, types and tests of moon-desktop (src-tauri)."
echo "Ignored in source:"
grep -E '^test .*\.\.\. ignored' "$log" || echo "none"

# A crash or a kill leaves targets without a result, and so without names.
grep -q 'Running unittests' "$log" || stop "No Rust test ran."
ended=$(sed -nE 's/^error: ([0-9]+) targets failed:$/\1/p' "$log")
with_result=$(grep -c '^test result: FAILED' "$log" || true)
[ "${ended:-0}" = "$with_result" ] || stop "A test program ended without a result."
[ "$status" = 0 ] || [ "$with_result" != 0 ] || stop "The tests ended with status $status."

listed=$(grep -vE '^(#|$)' "$list" | sort -u)
found=$(not_passed)
echo "CANNOT PASS HERE, as listed, so NOT CHECKED by this run:"
comm -12 <(echo "$listed") <(echo "$found")
echo "Failed or skipped, and not listed:"
unlisted=$(comm -13 <(echo "$listed") <(echo "$found"))
echo "${unlisted:-none}"
echo "Listed, but passed or gone, so take it off the list:"
outdated=$(comm -23 <(echo "$listed") <(echo "$found"))
echo "${outdated:-none}"
[ -z "$unlisted$outdated" ] || stop "The tests above differ from the list."
echo "RESULT: every other test passed."
