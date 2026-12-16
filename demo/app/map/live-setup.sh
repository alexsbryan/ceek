#!/bin/bash
# live-setup.sh : a copy of the QUIC data root and its mail source, so the map
# can be shown taking new mail through `ceek-enrich update` without touching
# the study's record (quic-data) or its staging. Copies once; re-run is a no-op.
#   ~/dev/cec-hitl/quic-live/          the data root (indexes, recipes)
#   ~/dev/cec-hitl/quic-live-src/mail  the list's monthly archives
set -u
H=$HOME/dev/cec-hitl
LIVE=$H/quic-live
SRC=$H/quic-live-src/mail
if [ ! -d "$LIVE/indexes/quic-mail" ]; then
  mkdir -p "$LIVE"
  cp -a "$H/quic-data/indexes" "$H/quic-data/recipes" "$LIVE/"
  mkdir -p "$LIVE/receipts" "$LIVE/logs"
fi
if [ ! -d "$SRC" ]; then
  mkdir -p "$SRC"
  cp -a "$HOME/.svrnmesh/corpora-staging/ietf-quic/mail/." "$SRC/"
fi
du -sh "$LIVE" "$SRC"
ls "$SRC" | tail -2
