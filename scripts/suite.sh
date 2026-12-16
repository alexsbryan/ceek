#!/usr/bin/env bash
# Run named test modules of one test target and fail if any module passed
# zero tests: a name filter that matches nothing, or matches only #[ignore]d
# tests, exits 0 under cargo, which would close a row on tests that never ran.
#
#   scripts/suite.sh <package> <test-target> <module>...
#   scripts/suite.sh ceek-serve main oicp_search_e2e oicp_records_e2e
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
[ $# -ge 3 ] || { echo "usage: scripts/suite.sh <package> <test-target> <module>..." >&2; exit 2; }
pkg="$1"; target="$2"; shift 2
rc=0
for module in "$@"; do
    out=$(cargo test -p "$pkg" --test "$target" -- "${module}::" </dev/null 2>&1); code=$?
    passed=$(printf '%s\n' "$out" | sed -n 's/^test result: [A-Za-z]*\. \([0-9][0-9]*\) passed.*/\1/p' | awk '{s+=$1} END {print s+0}')
    summary=$(printf '%s\n' "$out" | grep -E '^test result:' | tail -1)
    if [ "$code" -ne 0 ]; then
        echo "FAILED  $module (exit $code) ${summary}"; printf '%s\n' "$out" | tail -20; rc=1
    elif [ "$passed" -eq 0 ]; then
        echo "NEVER RAN  $module: no test passed in $pkg --test $target (${summary:-no test matched})"; rc=1
    else
        echo "passed  $module ($passed passed) ${summary}"
    fi
done
exit "$rc"
