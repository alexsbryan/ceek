#!/usr/bin/env bash
# notes.sh : the meeting record fetch.sh pulled, as one JSONL file of
# documents, $CEEK_TUTORIAL/quic/source/notes.jsonl:
#   {id, kind, meeting, date, title, people, text}
# kind is "minutes" (each meeting's, the last version) or "chat" (each
# session's chat log, as lines "HH:MM Name: words"); date is ISO, the
# meeting's first day for minutes (from the IETF datatracker) and the
# session's start for a chat. Minutes come as HTML, markdown, text or PDF and
# are turned to plain text. Needs jq, curl, pandoc and pdftotext.
set -u
. "$(dirname "$0")/env.sh"
for t in jq curl pandoc pdftotext; do command -v $t >/dev/null || { echo "needs $t" >&2; exit 2; }; done
J=$SRC/notes.jsonl; : > "$J"
DATES=$T/meeting-dates.txt; touch "$DATES"
meeting_date() { # <meeting number or interim name> -> YYYY-MM-DD, asked once
  local d; d=$(awk -v m="$1" '$1 == m {print $2}' "$DATES")
  if [ -z "$d" ]; then
    d=$(curl -s -m 30 "https://datatracker.ietf.org/api/v1/meeting/meeting/?number=$1&format=json" | jq -r '.objects[0].date // empty')
    [ -n "$d" ] && echo "$1 $d" >> "$DATES"
  fi
  echo "$d"
}
to_text() { case "$1" in *.html) pandoc -f html -t plain --wrap=none "$1" ;; *.pdf) pdftotext -layout "$1" - ;; *) cat "$1" ;; esac; }
n=0
for dir in "$SRC"/proceedings/*/; do
  m=$(basename "$dir")
  f=$(ls "$dir"minutes/minutes-* 2>/dev/null | sort -V | tail -1)
  if [ -n "$f" ]; then
    d=$(meeting_date "$m")
    to_text "$f" | jq -Rsc --arg id "$(basename "$f")" --arg m "$m" --arg d "$d" \
      '{id: $id, kind: "minutes", meeting: $m, date: $d, title: ("QUIC working group minutes, meeting " + $m + " (" + $d + ")"), people: [], text: .}' >> "$J"
    n=$((n + 1))
  fi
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
echo "$n documents in $J"
jq -r 'select(.date == "") | "no date (the datatracker did not answer): " + .id' "$J"
echo "next: $(dirname "$0")/install.sh"
