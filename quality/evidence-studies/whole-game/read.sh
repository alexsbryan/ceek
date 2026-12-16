#!/bin/bash
# read.sh CORPUS [CHAPTERS]: the whole-game graph's read, in its frozen configuration, then RESOLVE and build.
# The base and the twin are read with exactly these settings, so a difference between their graphs is the
# treatment's, not the reader's:
# - Flash at :9799 at the GGUF's sampling; window thinking 2048, other phases 1024 (bench.sh's overrides);
# - SOVEREIGN_WINDOW_SCHEMA=1;
# - SOVEREIGN_WINDOW_MAX_CLAIMS=20 (FINDINGS §11: at 40 a full window kept 0-13 claims; at 20, three of four
#   kept all 20);
# - SOVEREIGN_WINDOW_SLIM_HEADER=1 (§10: a turn's header outweighed its words, 19-30k prompt tokens a window).
# CHAPTERS (sec_00001,...) reads those windows only and stops; without it, the whole corpus, resuming from the
# answers already recorded (--asker recorded), then RESOLVE and the build.
set -uo pipefail
# One block, read whole before it runs: bash reads a script as it goes, and this file was once edited while
# a read ran from it (2026-11-13). Wrapped, an edit cannot reach a running copy.
{
# Run from a content-addressed copy, so a running read's script is its content and an edit is a new file by
# construction (oc-x94dkx, 2026-11-13).
if [ -z "${READ_SH_COPY:-}" ]; then
  self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
  copy=$HOME/.svrnmesh/bench-corpora/evidence-studies/test2-data/read-$(sha256sum "$self" | cut -c1-8).sh
  [ -f "$copy" ] || cp "$self" "$copy"
  READ_SH_COPY=1 READ_SH_ROOT=${READ_SH_ROOT:-$(cd "$(dirname "$0")/../../.." && pwd)} exec bash "$copy" "$@"
fi
C=$1; CH=${2:-}
ROOT=${READ_SH_ROOT:-$(cd "$(dirname "$0")/../../.." && pwd)}
D=$HOME/.svrnmesh/bench-corpora/evidence-studies/test2-data
B=$ROOT/target/evidence/debug/ceek-enrich
L=$D/read-$C.log
export SOVEREIGN_DATA_DIR=$D SOVEREIGN_DAEMON_URL=http://127.0.0.1:9799 SOVEREIGN_INFERENCE_TIMEOUT_SECS=1200 \
  SOVEREIGN_EMBED_TIMEOUT_SECS=1800 RUST_LOG=info NO_COLOR=1 SOVEREIGN_WINDOW_SCHEMA=1 \
  SOVEREIGN_WINDOW_MAX_CLAIMS=20 SOVEREIGN_WINDOW_SLIM_HEADER=1
cd "$ROOT"
# The read's configuration, recorded beside the corpus: arms.py's G refuses a graph whose record is missing
# or differs from this script's, so no G answers from a graph read under settings nobody recorded.
python3 -I - "$D/enrichment/$C/read-config.json" "$0" "$B" <<'P'
import hashlib, json, os, sys
out, script, binary = sys.argv[1:4]
cfg = {k: os.environ[k] for k in sorted(os.environ) if k.startswith("SOVEREIGN_WINDOW_")}
cfg["script_sha256"] = hashlib.sha256(open(script, "rb").read()).hexdigest()
cfg["cec_enrich_sha256"] = hashlib.sha256(open(binary, "rb").read()).hexdigest()
cfg["phase_overrides"] = json.load(open(os.path.join(os.path.dirname(out), "config.json"))).get("phase_overrides")
cfg["id"] = hashlib.sha256(json.dumps(cfg, sort_keys=True).encode()).hexdigest()[:16]
if os.path.exists(out) and json.load(open(out))["id"] != cfg["id"]:
    sys.exit(f"read-config differs from the one this corpus was read under: {out}")
json.dump(cfg, open(out, "w"), indent=1)
print("read-config", cfg["id"])
P
[ $? -eq 0 ] || exit 1
step() { echo "STEP $1 start $(date +%H:%M:%S)" | tee -a "$L"; shift; "$@" >> "$L" 2>&1; rc=$?; echo "STEP exit $rc $(date +%H:%M:%S)" | tee -a "$L"; return $rc; }
if [ -n "$CH" ]; then
  step extract-chapters nice -n 5 "$B" extract "$C" --chapters "$CH" --asker recorded
  exit
fi
step extract nice -n 5 "$B" extract "$C" --full --asker recorded
step resolve nice -n 5 "$B" resolve "$C" --phase all --asker recorded
step build nice -n 5 "$B" build "$C" --skip extract --skip resolve --skip backfill
exit
}
