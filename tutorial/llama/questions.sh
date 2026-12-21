#!/usr/bin/env bash
# questions.sh [--issue N] [--file PATH] [--person LOGIN] : the record
# llama-cpp-discussions asked from the shell, no chat app and no model: the
# door's `documents` tool run by `ceek tool`, and typed queries over the graph
# run by `ceek ask --query`. Each call is printed before its answer.
#
# The typed queries are the five shapes of the film's 1,000 questions
# (docs/EVIDENCE_LEDGER.md row 42), asked here of subjects you name. Named
# none, it takes them from the record: the newest merged pull request that
# closes an issue gives the issue, a file and the issue's reporter. This is a
# way to see the shapes answered on your record. It is not that test: nothing
# is drawn, no key is held and nothing is scored (docs/TUTORIAL.md says what
# the test needs that is not here).
#
# A name is matched exactly (`--name-match exact`): left to the default, an
# issue number the record does not hold is read as a number one or two digits
# from it, and the answer is that other issue's.
#   RECORD names the record (llama-cpp-discussions).
set -u
. "$(dirname "$0")/env.sh"
R=${RECORD:-llama-cpp-discussions}
issue=""; file=""; person=""
while [ $# -gt 0 ]; do
  case $1 in
    --issue) issue=${2:?--issue N}; shift 2 ;;
    --file) file=${2:?--file PATH}; shift 2 ;;
    --person) person=${2:?--person LOGIN}; shift 2 ;;
    *) echo "usage: questions.sh [--issue N] [--file PATH] [--person LOGIN]" >&2; exit 2 ;;
  esac
done
command -v jq >/dev/null || { echo "needs jq" >&2; exit 2; }
[ -e "$SOVEREIGN_DATA_DIR/indexes/$R/atlas/atoms.json" ] || {
  echo "no graph of $R in $SOVEREIGN_DATA_DIR yet: run $(dirname "$0")/fetch.sh and then install.sh" >&2; exit 2
}
docs() { # <what> <arguments JSON> <jq of the result>
  echo; echo "## $1"; echo "\$ ceek tool documents '$2'"
  "$CEEK" tool documents "$2" --json --corpus "$R" | jq -r "$3" || exit 1
}
graph() { # <what> <typed query JSON>
  echo; echo "## $1"; echo "\$ ceek ask $R --name-match exact --query '$2'"
  "$CEEK" ask "$R" --name-match exact --query "$2" --json 2>"$T/questions.err" \
    | jq -r '"\(.rows | length) row(s); the answer word: \(.answer) (\(.answer_why))", (.rows[] | "  \(.name)"), (.notes[]? | "  note: \(.)")' \
    || { tail -3 "$T/questions.err" >&2; exit 1; }
}
field() { # <where JSON> <field> : that field of the newest document the filter keeps
  "$CEEK" tool documents "{\"corpus\":\"$R\",\"where\":$1,\"sort_by\":\"createdAt\",\"descending\":true,\"limit\":1,\"show\":[\"$2\"],\"passages\":0,\"index_chars\":0}" \
    --json --corpus "$R" | jq -r --arg f "$2" '.rows[0].fields[$f] // empty | if type == "array" then .[0] else . end'
}

echo "# The record"
docs "Documents by kind (fetch.sh printed the same counts from GitHub's pages)" \
  "{\"corpus\":\"$R\",\"group_by\":\"kind\",\"count_only\":true}" \
  '.groups[] | "\(.[1]) of kind \(.[0])"'
docs "Merged pull requests by the month they were opened" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"change\"},\"group_by\":\"createdAt\",\"bucket\":\"month\",\"count_only\":true,\"limit\":200}" \
  '.groups | sort_by(.[0]) | .[] | "  \(.[0]): \(.[1])"'
docs "The film's change: pull request 6127 (a --since fetch after March 2024 does not hold it, and says so)" \
  "{\"corpus\":\"$R\",\"where\":{\"kind\":\"change\",\"change_number\":6127},\"show\":[\"mergedAt\",\"merge_commit\",\"files\"],\"passages\":0}" \
  '"\(.scope.kept_by_where) of \(.scope.documents_in_record) documents", (.rows[] | "  \(.title)\n  merged \(.fields.mergedAt) as \(.fields.merge_commit)\n  changed \(.fields.files | if type == "array" then join(", ") else . end)")'

if [ -z "$issue" ]; then
  issue=$(field '{"kind":"change","closes":{"exists":true}}' closes)
  [ -n "$issue" ] || { echo; echo "no merged pull request of this record closes an issue: name one with --issue"; exit 0; }
  [ -n "$file" ] || file=$(field "{\"kind\":\"change\",\"closes\":$issue}" files)
fi
[ -n "$person" ] || person=$(field "{\"kind\":\"issue\",\"issue_number\":$issue}" author)
newest=$(field '{"kind":"issue"}' issue_number)

echo; echo "# The five shapes, asked of issue $issue${file:+, the file $file}${person:+ and $person}"
graph "One hop: which merged pull requests fixed issue #$issue?" \
  "{\"target_type\":\"change\",\"relations\":[{\"relation\":\"fixes\",\"other_type\":\"issue\",\"other_name\":\"$issue\"}]}"
[ -z "$newest" ] || graph "Empty, when it is: which merged pull requests fixed issue #$newest (the newest issue)?" \
  "{\"target_type\":\"change\",\"relations\":[{\"relation\":\"fixes\",\"other_type\":\"issue\",\"other_name\":\"$newest\"}]}"
[ -z "$file" ] || graph "By a file: which issues were fixed by merged pull requests that changed $file?" \
  "{\"target_type\":\"issue\",\"relations\":[{\"relation\":\"fixes\",\"other_type\":\"change\",\"where\":{\"relations\":[{\"relation\":\"touches\",\"other_type\":\"file\",\"other_name\":\"$file\"}]}}]}"
graph "Files of an issue: which files were changed by the merged pull request(s) that fixed issue #$issue?" \
  "{\"target_type\":\"file\",\"relations\":[{\"relation\":\"touches\",\"other_type\":\"change\",\"where\":{\"relations\":[{\"relation\":\"fixes\",\"other_type\":\"issue\",\"other_name\":\"$issue\"}]}}]}"
[ -z "$person" ] || graph "Openers: who opened the merged pull requests that fixed issues reported by $person?" \
  "{\"target_type\":\"person\",\"relations\":[{\"relation\":\"authored\",\"other_type\":\"change\",\"where\":{\"relations\":[{\"relation\":\"fixes\",\"other_type\":\"issue\",\"where\":{\"relations\":[{\"relation\":\"reported\",\"other_type\":\"person\",\"other_name\":\"$person\"}]}}]}}]}"
