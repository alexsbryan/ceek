#!/bin/bash
# notes.sh : the QUIC working group's meeting record as one JSONL file of
# documents: each meeting's minutes, each session's chat log and each
# session recording's machine transcript (transcribe.sh):
#   {id, kind, meeting, date, title, people, text}
# kind is "minutes", "chat" or "transcript"; date is ISO (the session's start for a chat
# log, the meeting's first day for minutes); people is the chat's authors.
# Minutes come as HTML, markdown, text or PDF; each is turned to plain text
# (pandoc, pdftotext). Of several versions (-00, -01) the last is kept.
# A chat log is rendered as lines "HH:MM Name: words", the shape of a
# transcript. Writes $OUT/notes.jsonl.
set -u
Q=${Q:-$HOME/.svrnmesh/corpora-staging/ietf-quic}
OUT=${OUT:-$Q/notes}
mkdir -p "$OUT"
J=$OUT/notes.jsonl; : > "$J"
meeting_date() { # <number or interim name> -> YYYY-MM-DD
  local m=$1 c=$OUT/.dates
  touch "$c"
  local d; d=$(awk -v m="$m" '$1==m {print $2}' "$c")
  if [ -z "$d" ]; then
    d=$(curl -s -m 30 "https://datatracker.ietf.org/api/v1/meeting/meeting/?number=$m&format=json" | jq -r '.objects[0].date // empty')
    [ -n "$d" ] && echo "$m $d" >> "$c"
  fi
  echo "$d"
}
to_text() { # <file>
  case "$1" in
    *.html) pandoc -f html -t plain --wrap=none "$1" ;;
    *.pdf) pdftotext -layout "$1" - ;;
    *) cat "$1" ;;
  esac
}
n=0
for dir in "$Q"/proceedings/*/; do
  m=$(basename "$dir")
  # minutes: the last version
  f=$(ls "$dir"minutes/minutes-* 2>/dev/null | sort -V | tail -1)
  if [ -n "$f" ]; then
    d=$(meeting_date "$m")
    to_text "$f" | jq -Rs --arg id "$(basename "$f")" --arg m "$m" --arg d "$d" \
      '{id: $id, kind: "minutes", meeting: $m, date: $d, title: ("QUIC working group minutes, meeting " + $m + " (" + $d + ")"), people: [], text: .}' -c >> "$J"
    n=$((n + 1))
  fi
  # chat logs: per session, the last version
  for s in $(ls "$dir"chatlog/ 2>/dev/null | sed -E 's/-[0-9]+\.json$//' | sort -u); do
    f=$(ls "$dir"chatlog/"$s"-*.json | sort -V | tail -1)
    jq -c --arg id "$(basename "$f")" --arg m "$m" '
      def clean: gsub("<[^>]+>"; "") | gsub("&amp;"; "&") | gsub("&lt;"; "<") | gsub("&gt;"; ">") | gsub("&quot;"; "\"") | gsub("&#39;"; "'"'"'");
      (.[0].time // "") as $t0 |
      {id: $id, kind: "chat", meeting: $m, date: ($t0 | .[0:10]),
       title: ("QUIC working group session chat, meeting " + $m + " (" + ($t0 | .[0:16] | sub("T"; " ")) + " UTC)"),
       people: ([.[].author] | unique),
       text: ([.[] | ((.time | .[11:16]) + " " + .author + ": " + (.text | clean))] | join("\n"))}' "$f" >> "$J"
    n=$((n + 1))
  done
done
# transcripts (transcribe.sh): turns "[H:MM:SS] speaker N: words". The
# speaker numbers are the diarizer's (Sortformer tells at most four voices
# apart), not people, and the words are machine-heard: the header says so.
for f in "$Q"/transcripts/*.json; do
  [ -e "$f" ] || continue
  name=$(basename "$f" .json)
  m=$(awk -F'\t' -v n="$name" '$1 == n {print $2}' "$Q/recordings.tsv")
  url=$(awk -F'\t' -v n="$name" '$1 == n {print $3}' "$Q/recordings.tsv")
  d=$(meeting_date "$m")
  jq -c --arg id "$name" --arg m "$m" --arg d "$d" --arg url "$url" '
    def hms: (. | floor) as $s | "\($s / 3600 | floor):\(($s % 3600 / 60 | floor) | tostring | if length < 2 then "0" + . else . end):\(($s % 60) | tostring | if length < 2 then "0" + . else . end)";
    (reduce .words[] as $w ([]; if length > 0 and .[-1].speaker == $w.speaker then .[-1].words += [$w.word] else . + [{speaker: $w.speaker, start: $w.start, words: [$w.word]}] end)) as $turns
    | {id: $id, kind: "transcript", meeting: $m, date: $d,
       title: ("QUIC working group session recording, transcribed, meeting " + $m + " (" + $d + ")"),
       people: [],
       text: ("Machine transcript of the session recording (" + $url + "), made with Parakeet TDT 0.6B v3 and Sortformer. Words may be misheard (QUIC is often heard as \"quick\", IETF as \"ITF\"); speaker numbers tell voices apart within this recording only and name no one: a person is known only when named aloud.\n\n"
         + ($turns | map("[" + (.start | hms) + "] speaker " + (.speaker | tostring) + ": " + (.words | join(" "))) | join("\n")))}' "$f" >> "$J"
  n=$((n + 1))
done
echo "$n documents in $J"
jq -r '[.kind, .meeting, .date, (.text | length)] | @tsv' "$J" | sort -k3 | awk '{k[$1]++; c[$1]+=$4} END {for (x in k) print x, k[x], "docs", c[x], "chars"}'
jq -r 'select(.date == "") | "no date: " + .id' "$J"
