#!/usr/bin/env bash
# manual.sh [--all] : where llama.cpp's manual and its code disagree. Each
# question is a typed query in queries/, run over the record llama-cpp-findings
# by `ceek ask --query`: no chat app and no model. A row is one statement of
# the documentation, then every statement of the code the query joined it to,
# each quoted from its file, and the citation token of the documentation's
# side (`ceek tool check` reopens a token; an answer's --json has every one).
#
# Two queries hold the film's finding and its four like it, and are printed
# in full. The other fifteen are counted; --all prints their rows too.
#
# A row is where the rules found the two sides apart, not yet a fault: read
# each against the code. Of this commit's rows, docs/TUTORIAL.md names the
# five that stood after that reading, and why the others fell.
#   RECORD names the record (llama-cpp-findings).
set -u
. "$(dirname "$0")/env.sh"
R=${RECORD:-llama-cpp-findings}
all=0
case ${1:-} in '') ;; --all) all=1 ;; *) echo "usage: manual.sh [--all]" >&2; exit 2 ;; esac
command -v jq >/dev/null || { echo "needs jq" >&2; exit 2; }
[ -e "$SOVEREIGN_DATA_DIR/indexes/$R/atlas/atoms.json" ] || {
  echo "no graph of $R in $SOVEREIGN_DATA_DIR yet: run $(dirname "$0")/code.sh and then install.sh" >&2; exit 2
}
ROWS='.rows[] |
  "  \(.cites[0].doc | sub("^llama.cpp:"; "")): \(.cites[0].quote | gsub("\\s+"; " ") | .[0:200])",
  (.cites[1:][] | "      \(.kind)  \(.doc | sub("^llama.cpp:"; "")): \(.quote | gsub("\\s+"; " ") | .[0:160])"),
  ((.attributes.__resolve_lookups // {} | to_entries[] | .value | select(all(.[]; .matched == [])) | .[0]
    | "      no \(.of) the code spells is \"\(.key)\"")),
  "      [\(.cites[0].token)]"'
total=0
ask() { # <query name> <what it asks> <print rows: 1 or 0>
  local out n
  out=$("$CEEK" ask "$R" --query "$(cat "$HERE/queries/$1.json")" --json 2>"$T/manual.err") || {
    tail -3 "$T/manual.err" >&2; echo "the query $1 did not run" >&2; exit 1
  }
  n=$(printf '%s' "$out" | jq '.rows | length') || exit 1
  total=$((total + n))
  if [ "$3" = 1 ] || [ $all = 1 ]; then
    echo; echo "## $2: $n"; echo "\$ ceek ask $R --query \"\$(cat tutorial/llama/queries/$1.json)\""
    printf '%s' "$out" | jq -r "$ROWS"
  else
    printf '  %3s  %s (%s)\n' "$n" "$2" "$1"
  fi
}

echo "# The manual and the code disagree"
ask default-via-member "A request field's documented default, and another first value for the member the code reads it into" 1
ask option-default-via-member "An option's documented default, and another first value for the member its help text prints" 1

echo; echo "# The other ways the two can be apart (rows; --all prints them)"
ask default-direct "A request field's documented default, and another value the code gives the same name" 0
ask default-direct-word "The same, for a default of true or false" 0
ask default-via-member-word "A request field's documented true or false, and another first value for its member" 0
ask field-unread "A documented request field no code reads" 0
ask option-default-docs "An option's default, stated two ways in the documentation" 0
ask option-default-help "An option's documented default, and another in its own help text" 0
ask option-default-unspelled "An option with a documented default that no code file spells" 0
ask option-unspelled "A documented option no code file spells" 0
ask option-values "The values the documentation lists for an option, and others in the code's usage text" 0
ask env-unspelled "A documented environment or build variable no code file spells" 0
ask build-default-number "A documented build default (a number), and another in the build files" 0
ask build-default-switch "A documented build switch, and another default in the build files" 0
ask endpoint-method "A documented endpoint, registered in the code under another method" 0
ask endpoint-unspelled "A documented endpoint no code file spells" 0
ask program-unbuilt "A program the documentation runs that no build file defines" 0
echo; echo "$total rows from 17 queries over $R"
