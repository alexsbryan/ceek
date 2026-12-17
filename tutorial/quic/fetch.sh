#!/usr/bin/env bash
# fetch.sh [--since YYYY-MM] : pull the IETF QUIC working group's public
# record from the IETF's own rsync server, into $CEEK_TUTORIAL/quic/source:
#   mail/         the quic@ietf.org list, one mbox file a month (2016 on)
#   proceedings/  each meeting's minutes and session chat logs
# --since keeps the months from YYYY-MM on (a quicker first run: a year of
# mail is about 20 MB). Run it again later to pull what arrived since; rsync
# fetches only what changed. Needs rsync.
# The record is public (IETF mailing list archives and proceedings); it is
# kept on your computer and never republished.
set -u
. "$(dirname "$0")/env.sh"
since=""
[ "${1:-}" = --since ] && since=${2:?--since YYYY-MM}
command -v rsync >/dev/null || { echo "needs rsync" >&2; exit 2; }
mkdir -p "$SRC/mail" "$SRC/proceedings"
if [ -n "$since" ]; then
  rsync --list-only rsync.ietf.org::mailman-archive/quic/ | awk '{print $NF}' \
    | grep -E '^[0-9]{4}-[0-9]{2}\.mail$' | awk -v s="$since" 'substr($0, 1, 7) >= s' > "$T/months.txt"
  rsync -a --files-from="$T/months.txt" rsync.ietf.org::mailman-archive/quic/ "$SRC/mail/"
else
  rsync -a --include='*.mail' --exclude='*' rsync.ietf.org::mailman-archive/quic/ "$SRC/mail/"
fi
# QUIC has met at every IETF meeting from 96 (July 2016), and at interims.
meetings=$(rsync --list-only rsync.ietf.org::proceedings/ | awk '{print $NF}' \
  | grep -E '^(9[6-9]|1[0-9][0-9]|interim-[0-9]{4}-quic-[0-9]+)$')
for m in $meetings; do
  case $m in
    interim-*) inc=(--include='minutes/*' --include='chatlog/*') ;;
    *) inc=(--include='minutes/*-quic-*' --include='chatlog/*-quic-*') ;;
  esac
  rsync -a --prune-empty-dirs --include='*/' "${inc[@]}" --exclude='*' \
    "rsync.ietf.org::proceedings/$m/" "$SRC/proceedings/$m/" 2>/dev/null
done
echo "mail: $(ls "$SRC/mail" | wc -l | tr -d ' ') months, $(du -sh "$SRC/mail" | cut -f1)"
echo "minutes: $(find "$SRC/proceedings" -path '*/minutes/*' -type f | wc -l | tr -d ' '), chat logs: $(find "$SRC/proceedings" -path '*/chatlog/*' -type f | wc -l | tr -d ' ')"
echo "next: $(dirname "$0")/notes.sh"
