#!/bin/bash
# fetch.sh : pull the IETF QUIC working group's public record to disk.
#   mail/        the quic@ietf.org list, monthly text archives (rsync)
#   issues/      quic-issues@ietf.org, the GitHub issue traffic as mail
#   proceedings/ every IETF meeting's QUIC agenda, minutes, chat log and
#                bluesheet (rsync proceedings/<meeting>/{agenda,minutes,
#                chatlog,bluesheets}/*-quic-*)
# Public record (IETF open records); kept local, never republished.
set -u
OUT=${OUT:-$HOME/.svrnmesh/corpora-staging/ietf-quic}
mkdir -p "$OUT/mail" "$OUT/issues" "$OUT/proceedings"
rsync -a rsync.ietf.org::mailman-archive/quic/ "$OUT/mail/"
rsync -a rsync.ietf.org::mailman-archive/quic-issues/ "$OUT/issues/"
# QUIC met at IETF 96 (Jul 2016) onward.
for m in $(seq 96 125); do
  rsync -a --prune-empty-dirs \
    --include='*/' \
    --include='agenda/*-quic-*' --include='minutes/*-quic-*' \
    --include='chatlog/*-quic-*' --include='bluesheets/*-quic-*' \
    --exclude='*' \
    "rsync.ietf.org::proceedings/$m/" "$OUT/proceedings/$m/" 2>/dev/null
done
# Interim meetings (2017-2025): folders interim-YYYY-quic-NN.
for m in $(rsync --list-only rsync.ietf.org::proceedings/ | awk '{print $NF}' | grep -E '^interim-[0-9]{4}-quic-[0-9]+$'); do
  rsync -a --prune-empty-dirs \
    --include='*/' --include='agenda/*' --include='minutes/*' \
    --include='chatlog/*' --include='bluesheets/*' --exclude='*' \
    "rsync.ietf.org::proceedings/$m/" "$OUT/proceedings/$m/" 2>/dev/null
done
du -sh "$OUT"/*
for k in agenda minutes chatlog bluesheets; do
  printf '%s %s\n' "$k" "$(find "$OUT/proceedings" -path "*/$k/*" -type f | wc -l)"
done
