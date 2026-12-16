#!/bin/bash
# install-mail.sh : the QUIC working group's mailing list as one record
# (quic-mail), with the general work-mail recipe and nothing changed but its
# id and name. The list's monthly archives are mbox files; the email
# extractor reads them as they are. Index only (search and vectors, no
# reading pass).
#   env DATA (~/dev/cec-hitl/quic-data), BIN (bin/ceek-enrich-97219d38)
set -u
H=$HOME/dev/cec-hitl
SRC=${SRC:-$HOME/.svrnmesh/corpora-staging/ietf-quic/mail}
DATA=${DATA:-$H/quic-data}
BIN=${BIN:-$H/bin/ceek-enrich-97219d38}
ID=${ID:-quic-mail}
NAME=${NAME:-IETF QUIC working group mailing list (quic@ietf.org), 2016 onward}
mkdir -p "$DATA/game-recipes" "$DATA/logs"
R=$DATA/game-recipes/$ID.recipe.toml
sed -e "s/^id = \"mail-kitchen\"/id = \"$ID\"/" \
    -e "0,/^name = /s|^name = .*|name = \"$NAME\"|" \
    "$H/game-data3/game-recipes/mail-kitchen.recipe.toml" > "$R"
grep -E '^(id|name) =' "$R"
echo "source: $(ls "$SRC" | wc -l) files, $(du -sh "$SRC" | cut -f1)"
time choom -n 1000 -- toolbox run -c sovereign-vulkan env SOVEREIGN_DATA_DIR="$DATA" CEEK_MODELS="$H/work-recipe/models.toml" \
  "$BIN" install "$R" --param path="$SRC" --index-only < /dev/null > "$DATA/logs/install-$ID.log" 2>&1
echo "install rc=$?"; tail -6 "$DATA/logs/install-$ID.log"
