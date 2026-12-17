#!/usr/bin/env bash
# install.sh : the mail and the meeting notes as two records, quic-mail and
# quic-notes, in this chapter's data root. Index only: full-text search and
# vectors, no reading model. Needs the embedding server your models file's
# [embed] names (run `ceek guide`: it is the first step). The full list
# (about 200 MB, 2016 on) takes about 50 minutes on a laptop CPU; a year of it
# (fetch.sh --since) a few.
# Run it again after a stop: install resumes where it stopped.
set -u
. "$(dirname "$0")/env.sh"
[ -d "$SRC/mail" ] || { echo "no mail yet: run $(dirname "$0")/fetch.sh" >&2; exit 2; }
[ -s "$SRC/notes.jsonl" ] || { echo "no notes yet: run $(dirname "$0")/notes.sh" >&2; exit 2; }
mkdir -p "$T/logs"
"$CEEK" install "$HERE/quic-mail.recipe.toml" --param path="$SRC/mail" --index-only < /dev/null 2>&1 | tee "$T/logs/install-quic-mail.log" | grep -E '^  |error' | tail -5
[ "${PIPESTATUS[0]}" = 0 ] || { echo "the mail install stopped: $T/logs/install-quic-mail.log" >&2; exit 1; }
"$CEEK" install "$HERE/quic-notes.recipe.toml" --param path="$SRC/notes.jsonl" --index-only < /dev/null 2>&1 | tee "$T/logs/install-quic-notes.log" | grep -E '^  |error' | tail -5
[ "${PIPESTATUS[0]}" = 0 ] || { echo "the notes install stopped: $T/logs/install-quic-notes.log" >&2; exit 1; }
echo "installed in $SOVEREIGN_DATA_DIR"
echo "next: $(dirname "$0")/door.sh"
