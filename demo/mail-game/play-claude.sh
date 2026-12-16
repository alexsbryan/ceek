#!/bin/bash
# Play game questions through a ceek door with Claude Code as the MCP client
# (the subscription, no API key): the frontier arm beside play.sh's local model.
#   usage: play-claude.sh <run tag> <mailbox:question ...>   e.g. play-claude.sh h1 kitchen:7
# Claude gets the door's documents, read and check tools and nothing else: no
# built-in tools (so it cannot open keys/), no other MCP server, no user or
# project settings, hooks or CLAUDE.md (it runs from an empty folder). The
# question and the plan request are play.sh's words; the system text is the
# gather-loop's, less its note on cut results (Claude Code keeps its own room).
# Writes runs/<tag>/<mailbox>-q<N>/ (stream.jsonl, the whole transcript, and a
# summary.jsonl tally.sh reads, with check run on the answer as the loop does)
# and appends played.tsv: mailbox, question, kind, exit code (124 = out of
# time), seconds.
# Env: DOOR (http://127.0.0.1:28898/mcp), MODEL (haiku), BUDGET seconds (1500),
# TURNS (40, a runaway stop), ASKER (who "I" is when the record is no one
# person's, e.g. "the asker, who works with this whole collection"),
# MEMORY_DIR (desk/learn.sh: <box>-q<N>.md there, the notebook's notes for the
# question, follows it), EVIDENCE (1: team/evidence.sh plan's files there too).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/team/records.sh"
TAG=${1:?run tag}; shift
DOOR=${DOOR:-http://127.0.0.1:28898/mcp}
MODEL=${MODEL:-haiku}
BUDGET=${BUDGET:-1500}
TURNS=${TURNS:-40}
R=$HERE/runs/$TAG
mkdir -p "$R"
EMPTY=$(mktemp -d)
MCP=$(mktemp --suffix .json)
trap 'rm -rf "$EMPTY" "$MCP"' EXIT
printf '{"mcpServers":{"ceek":{"type":"http","url":"%s"}}}' "$DOOR" > "$MCP"
for item in "$@"; do
  box=${item%%:*}; q=${item#*:}
  keys=$HERE/keys/$box/questions.tsv
  [ -f "$keys" ] || { echo "$item: no keys at $keys" >&2; continue; }
  line=$(sed -n "${q}p" "$keys")
  [ -n "$line" ] || { echo "$item: no question $q in $keys" >&2; continue; }
  corpus=$(cut -f1 <<<"$line"); kind=$(cut -f2 <<<"$line"); question=$(cut -f3- <<<"$line")
  out=$R/$box-q$q
  mkdir -p "$out"
  # Whose record it is, from its name at the door: the CLI tells the model who
  # runs it, and in h6e a role took "me" for that person.
  # A corpus column may name several records (records.sh): each is searched
  # on its own, by its id.
  records=$(records_phrase "$corpus") || { echo "$item: $records" >&2; continue; }
  [[ $corpus == *,* ]] && records="$records. Search each of them (a tool call names one record): a matter can sit in any of them"
  system="In this session every question is about $records. \"I\", \"me\" and \"my\" in a \
question mean the person that record belongs to, as its name says: never you, and never whoever runs this. \
The tools here are documents, read, check; \
nothing else is available, so answer only from what they return, never from your own memory. When you have \
gathered enough, reply with the answer itself (no tool call): lead with the direct answer, then the evidence, \
and say plainly what you searched for and did not find."
  # A record that is no one person's (the desk's 16 mailboxes): ASKER names
  # who "I" is instead of the record's owner.
  [ -n "${ASKER:-}" ] && system=${system/\"I\", \"me\" and \"my\" in a question mean the person that record belongs to, as its name says: never you, and never whoever runs this./\"I\", \"me\" and \"my\" in a question mean $ASKER: never you.}
  # The notebook's notes for this question (memory.sh recall), when kept.
  notes=""
  [ -n "${MEMORY_DIR:-}" ] && [ -s "$MEMORY_DIR/$box-q$q.corrections.md" ] && notes="

$(cat "$MEMORY_DIR/$box-q$q.corrections.md")"
  [ -n "${MEMORY_DIR:-}" ] && [ -s "$MEMORY_DIR/$box-q$q.md" ] && notes="$notes

$(cat "$MEMORY_DIR/$box-q$q.md")"
  # Reuse (MEMORY_REUSE, default 1): plan from the notes, confirming what
  # they answer by opening their documents, and search only for the rest.
  # Told only which names and places to use, the searcher redid the research
  # (chain follow-ups: 16.5 searches against 15.75 cold, runs lc2 and cc1).
  [ -n "${MEMORY_DIR:-}" ] && [ -s "$MEMORY_DIR/$box-q$q.md" ] && [ "${MEMORY_REUSE:-1}" = 1 ] && [ "${EVIDENCE:-0}" != 1 ] && notes="$notes

Plan from these notes: for each part of the question a note already answers, open the documents it cites with \`read\` to confirm it rather than searching again; search only for the parts the notes do not cover. Do not repeat a search a note says found nothing unless with other words, other names or another record."
  # The notebook's evidence (team/evidence.sh plan, EVIDENCE=1): what earlier
  # questions established, re-checked, and the parts still to search. The
  # searcher's turns follow the parts left; with none left it does not run.
  turns=$TURNS
  if [ "${EVIDENCE:-0}" = 1 ] && [ -n "${MEMORY_DIR:-}" ]; then
    [ -s "$MEMORY_DIR/$box-q$q.covered.md" ] && notes="$notes

$(cat "$MEMORY_DIR/$box-q$q.covered.md")"
    [ -s "$MEMORY_DIR/$box-q$q.uncovered.md" ] && notes="$notes

$(cat "$MEMORY_DIR/$box-q$q.uncovered.md")

Search only for the parts still to search; what is established above was re-checked and needs no searching."
    [ -s "$MEMORY_DIR/$box-q$q.turns" ] && turns=$(<"$MEMORY_DIR/$box-q$q.turns")
    if [ "$turns" = 0 ]; then
      echo '{"type":"result","subtype":"skipped","result":"","total_cost_usd":0,"note":"every part settled by the notebook"}' > "$out/stream.jsonl"
      printf '%s\t%s\t%s\t%s\t%s\n' "$box" "$q" "$kind" "skipped" 0 >> "$R/played.tsv"
      continue
    fi
  fi
  user="$question$notes

Before any tool call, write a short plan:
1. What the answer must contain.
2. The parts it needs, one line each. For each part say what holds it: a field of the documents (filter or group on it), what a text is about (match the thing's own names, other names and spellings), or a judgment (read the passages and decide; its own words, such as oppose or words of blame, find some of its statements quickly but never all, so also find the texts by what they are about).
3. The tool calls, in order, and how the parts join.
Then gather with the tools, following your plan; change it when a result shows it is wrong."
  t0=$(date +%s)
  ( cd "$EMPTY" && timeout "$BUDGET" claude -p "$user" --model "$MODEL" \
      --setting-sources local --strict-mcp-config --mcp-config "$MCP" --tools "" \
      --allowedTools mcp__ceek__documents mcp__ceek__read mcp__ceek__check \
      --disallowedTools mcp__ceek__corpora mcp__ceek__grammar mcp__ceek__ask mcp__ceek__changed mcp__ceek__research \
      --append-system-prompt "$system" --max-turns "$turns" --no-session-persistence \
      --output-format stream-json --verbose < /dev/null > "$out/stream.jsonl" 2> "$out/stderr.log" )
  rc=$?
  secs=$(( $(date +%s) - t0 ))
  answer=$(jq -rs '[.[] | select(.type=="result")] | last | .result // ""' "$out/stream.jsonl")
  if [ -n "$answer" ]; then
    args=$(jq -nc --arg c "${corpus%%,*}" --arg q "$question" --arg a "$answer" '{corpus:$c, question:$q, answer:$a}')
    checked=$(curl -s -X POST "$DOOR" -H 'content-type: application/json' -H 'accept: application/json, text/event-stream' \
      -d "$(jq -nc --argjson a "$args" '{jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"check",arguments:$a}}')" \
      | jq -r '.result.content[0].text // ("ERROR: " + (.error.message // "no result"))')
    jq -sc --arg a "$answer" --arg c "$checked" --arg q "$question" --argjson s "$secs" --arg m "$MODEL" '
      ([.[] | select(.type=="result")] | last) as $r
      | {question:$q, model:$m, answer:$a, check:$c, seconds:$s,
         steps:($r.num_turns // 0),
         tool_calls:([.[] | select(.type=="assistant") | .message.content[]? | select(.type=="tool_use")] | length),
         subtype:$r.subtype, usage:$r.usage}' "$out/stream.jsonl" > "$out/summary.jsonl"
  fi
  printf '%s\t%s\t%s\t%s\t%s\n' "$box" "$q" "$kind" "$rc" "$secs" >> "$R/played.tsv"
done
