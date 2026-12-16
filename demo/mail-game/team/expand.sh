#!/bin/bash
# expand.sh <team-run> [question ...] : a second writer, whose input is the
# first writer's (prompt.txt) and, after it, the text of every email the
# screener kept (screen.sh) that no `read` above showed: by date, each cut to
# its share of CAP characters (at most PER, at least MIN). The question is
# repeated at the end.
#
# Why (2026-12-13, run h7-team, 8 questions): the screener kept 119 of the
# 125 key emails the searches matched, and 58 of the 62 the writer had not
# fully used; the writer used 84% of key emails it read in full.
#
# Writes <run>/<q>/prompt-x.txt, result-x.json, summary-x.jsonl.
#   env DOOR (http://127.0.0.1:28899/mcp), CAP (150000), PER (2500), MIN (400), JOBS (6)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
export GAME=$(dirname "$HERE") TEAMDIR=$HERE
RUN=${1:?team run, e.g. h7-team}; shift
export R=$GAME/runs/$RUN DOOR=${DOOR:-http://127.0.0.1:28899/mcp}
export CAP=${CAP:-150000} PER=${PER:-2500} MIN=${MIN:-400}
JOBS=${JOBS:-6}

door() {
  curl -s -X POST "$DOOR" -H 'content-type: application/json' \
    --data-binary "$(jq -cn --arg t "$1" --argjson a "$2" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:$t,arguments:$a}}')" \
    | jq -r '.result.content[0].text // ""' | sed -n '/^{/,$p'
}
export -f door

expand_one() { # <q>
  local q=$1 d=$R/$1 box=${1%-q*} n=${1##*-q} W per k question
  [ -s "$d/screen-picks.txt" ] || { echo "$q: no screen-picks.txt" >&2; return; }
  W=$(mktemp -d)
  question=$(sed -n "${n}p" "$GAME/keys/$box/questions.tsv" | cut -f3-)
  # Docs a read above already showed.
  awk '/^### read /{f=1; next} /^### /{f=0} f' "$d/prompt.txt" | sed -n '/^{/p' \
    | jq -r '(.documents // [])[] | select(type=="object") | .doc' 2>/dev/null | sort -u > "$W/read"
  grep -vxFf "$W/read" "$d/screen-picks.txt" > "$W/new" || true
  k=$(wc -l < "$W/new")
  per=$PER; [ "$k" -gt 0 ] && per=$(( CAP / k )); [ "$per" -gt "$PER" ] && per=$PER; [ "$per" -lt "$MIN" ] && per=$MIN
  split -l 40 "$W/new" "$W/b-"
  for b in "$W"/b-*; do
    [ -e "$b" ] || continue
    door read "$(jq -cn --arg c "mail-$box" --rawfile ids "$b" --argjson m "$per" \
      '{corpus:$c, doc:($ids | split("\n") | map(select(length > 0))), max_chars:$m}')" \
      | jq -c '(.documents // [])[] | select(type=="object") | {doc, sent: (.fields.sent // ""), chars, span, text}'
  done | jq -s -r 'sort_by(.sent)[] | "#### \(.doc)\(if .span[1] < .chars then " (first \(.span[1]) of \(.chars) characters)" else "" end)\n\(.text)\n"' > "$W/texts"
  {
    cat "$d/prompt.txt"
    echo
    echo "### Every other email the searches matched that may bear on the question ($k, sorted by a screener; those read above are not repeated), by date"
    echo
    cat "$W/texts"
    echo
    echo "Now answer, from everything above: $question"
  } > "$d/prompt-x.txt"
  E=$(mktemp -d)
  ( cd "$E" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" \
      --no-session-persistence --output-format json < "$d/prompt-x.txt" > "$d/result-x.json" 2>/dev/null )
  rm -rf "$E" "$W"
  jq -c --arg q "$q" '{case: $q, answer: (.result // ""), cost: (.total_cost_usd // 0), error: .is_error}' "$d/result-x.json" > "$d/summary-x.jsonl"
  printf '%s\tnew %d\tper %d\tprompt %d\tcost %s\n' "$q" "$k" "$per" "$(wc -c < "$d/prompt-x.txt")" "$(jq -r .cost "$d/summary-x.jsonl")"
}
export -f expand_one

qs=("$@"); [ ${#qs[@]} -gt 0 ] || qs=($(cd "$R" && ls -d *-q*))
printf '%s\n' "${qs[@]}" | xargs -P "$JOBS" -I{} bash -c 'expand_one {}'
