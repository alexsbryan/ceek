#!/usr/bin/env bash
# install.sh : the record sep-all as the film's build published it, from
# its Hugging Face repo: the documents, chunks, vectors and graph, no reading
# model and no source file. The repo is private: `hf auth login` with an
# account it is shared with (or HF_TOKEN). The models file's [embed] must be
# qwen3-embedding-0.6b, the space the record was embedded in (install checks
# before it fetches anything), with its server up for the searches after. The
# graph's own search vectors come with it, so nothing is embedded or read:
# about 10 minutes, most of it fetching 979 MB.
set -u
. "$(dirname "$0")/env.sh"
if [ -d "$SOVEREIGN_DATA_DIR/indexes/sep-all" ]; then
  echo "sep-all is already installed in $SOVEREIGN_DATA_DIR"; exit 0
fi
"$CEEK" install "$HERE/sep-all.hub.recipe.toml" < /dev/null 2>&1 \
  | tee "$T/logs/install.log" | grep -E '^  |error' | tail -8
[ "${PIPESTATUS[0]}" = 0 ] || { echo "the install stopped: $T/logs/install.log" >&2; exit 1; }
echo "installed in $SOVEREIGN_DATA_DIR"
echo "next: $(dirname "$0")/map.sh"
