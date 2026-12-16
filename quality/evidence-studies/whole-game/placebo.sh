#!/bin/bash
# placebo.sh: the placebo graph's pipeline check (WHOLE_GAME.md gate 0 check 5). A byte-identical copy of the base
# is installed and built through the same path, every phase answered from the base's recorded answers
# (BENCH_ASKER=replay: a question with no recorded answer is refused, never sent to a model). The check is one
# equality: the placebo's atoms.json hash equals the base's. If it does, the graph build is determinate, and a G pass
# on the placebo is exchangeable with a G pass on the base, so the noise floor may pool them. If not, the floor's
# pooling is invalid: stop and repair, not a larger N.
set -uo pipefail
{
HERE=$(cd "$(dirname "$0")" && pwd)
E=$HOME/.svrnmesh/bench-corpora/evidence-studies
D=$E/test2-data
cp "$E/court/court-graph/whole-game-base.jsonl" "$E/court/court-graph/wg-placebo.jsonl"
cmp "$E/court/court-graph/whole-game-base.jsonl" "$E/court/court-graph/wg-placebo.jsonl" || { echo "copy differs"; exit 1; }
python3 "$HERE/measure_recipe.py" "$HERE/.cache/recipe-measure.toml" >/dev/null
# the base's read settings exactly (read.sh's): bench.sh sets only SOVEREIGN_WINDOW_SCHEMA, so the others are passed
# to its extract; a difference here would make a hash mismatch a config difference, not indeterminacy (oc-x94dkx)
WIN="SOVEREIGN_WINDOW_SCHEMA=1 SOVEREIGN_WINDOW_MAX_CLAIMS=20 SOVEREIGN_WINDOW_SLIM_HEADER=1"
BENCH_RECIPE=$HERE/.cache/recipe-measure.toml BENCH_SEED=wg-base BENCH_ASKER=replay BENCH_UNTIL=resolve \
  bash "$HERE/../court-graph/bench.sh" wg-placebo wg-placebo.jsonl $WIN > "$D/placebo-build.log" 2>&1
# The graph's build is the base's and the twin's (WHOLE_GAME.md: read stopped at its build, then the tensions build
# from target/evidence-build with cluster and name skipped), answered by replay: bench.sh's own build runs the frozen
# read binary unrecorded, with cluster and name, and would reach the model
ROOT=$(cd "$HERE/../../.." && pwd)
( cd "$ROOT" && env SOVEREIGN_DATA_DIR="$D" SOVEREIGN_DAEMON_URL=http://127.0.0.1:9799 SOVEREIGN_INFERENCE_TIMEOUT_SECS=1200 \
    SOVEREIGN_EMBED_TIMEOUT_SECS=1800 RUST_LOG=info NO_COLOR=1 $WIN \
    target/evidence-build/debug/ceek-enrich build wg-placebo --asker replay --skip extract --skip resolve --skip backfill \
    --skip cluster --skip name ) > "$D/placebo-tensions.log" 2>&1
echo "STEP tensions (replay) exit $?" | tee -a "$D/bench-wg-placebo/run.log"
grep "^STEP" "$D/bench-wg-placebo/run.log"
misses=$(cat "$D/bench-wg-placebo/run.log" "$D/placebo-tensions.log" | grep -c "no answer recorded")
# every graph file G's bundle reads: atoms (claims, records), edges, and the tensions build judges. Present and absent
# are recorded apart (a build that skips tensions writes no file; an empty file is another fact), and equality is
# over the same present set. A build step that asks a model outside the answer store shows as a differing file:
# pipeline noise, reported as found, never dropped from the comparison to make it equal.
TENSIONS_SHA=$(sha256sum "$ROOT/target/evidence-build/debug/ceek-enrich" | cut -c1-16) python3 - "$D" "$misses" "$WIN" <<'P'
import hashlib, json, os, sys
D, misses, win = sys.argv[1], int(sys.argv[2]), sys.argv[3]
def f(corpus, name):
    p = os.path.join(D, "indexes", corpus, "atlas", name)
    return {"present": os.path.exists(p), "sha256": hashlib.sha256(open(p, "rb").read()).hexdigest() if os.path.exists(p) else None}
files = {n: {"base": f("wg-base", n), "placebo": f("wg-placebo", n)} for n in ("atoms.json", "edges.json", "tension_candidates.json")}
# The equality is modulo entity ids (oc-x94dkx's ruling, 2026-11-15): an entity id is hash(lookup_key(name) | type |
# corpus_id) (understanding-vocab/src/atoms.rs entity_content_hash), so a byte-identical copy under another corpus id
# mints other ids by construction, and a raw hash equality is a bar no placebo can meet. The base's files, with each
# entity id replaced by the placebo's id for the same (canonical name, type), must be byte-equal to the placebo's; the
# map must be one-to-one and cover every entity on both sides.
import re
def raw(corpus, name):
    p = os.path.join(D, "indexes", corpus, "atlas", name)
    return open(p, encoding="utf-8").read() if os.path.exists(p) else None
def ents(corpus):
    out = {}
    for a in json.loads(raw(corpus, "atoms.json"))["atoms"]:
        if a["atom_type"] == "Entity":
            k = (a["data"]["canonical_name"], a["data"].get("entity_type"))
            if k in out:
                sys.exit(f"{corpus}: two entities share {k}; the name map is not one-to-one")
            out[k] = a["data"]["id"]
    return out
eb, ep = ents("wg-base"), ents("wg-placebo")
idmap = {eb[k]: ep[k] for k in eb if k in ep}
covered = set(eb) == set(ep) and len(set(idmap.values())) == len(idmap) == len(eb)
unmapped = []
def rename(s):
    def sub(m):
        if m.group(0) not in idmap:
            unmapped.append(m.group(0))
        return idmap.get(m.group(0), m.group(0))
    return re.sub(r"entity-[0-9a-f]{16}", sub, s)
modulo = {}
for n in ("atoms.json", "edges.json", "tension_candidates.json"):
    b, p = raw("wg-base", n), raw("wg-placebo", n)
    modulo[n] = (b is None and p is None) or (b is not None and p is not None and rename(b) == p)
equal = covered and not unmapped and all(modulo.values()) and files["atoms.json"]["base"]["present"]
files["modulo_entity_ids"] = {"entities": {"base": len(eb), "placebo": len(ep), "one_to_one_and_covering": covered},
                              "unmapped_ids": len(unmapped), "equal": modulo}
rc = json.load(open(os.path.join(D, "enrichment/wg-base/read-config.json")))["id"]
# the Tension edges by pair, so a mismatch reads as which pair differed: none on the placebo, or other pairs, is the
# tension step re-judging instead of replaying (a replay-key fault), not indeterminacy (oc-x94dkx)
def tensions(corpus):
    p = os.path.join(D, "indexes", corpus, "atlas", "edges.json")
    if not os.path.exists(p):
        return None
    return sorted([e["source"], e["target"]] for e in json.load(open(p))["edges"] if e["edge_type"] == "Tension")
tb, tp = tensions("wg-base"), tensions("wg-placebo")
print(json.dumps({"check": "gate 0 check 5: the placebo graph's pipeline", "base_read_config": rc, "window_env": win,
                  "tensions_binary_sha256": os.environ.get("TENSIONS_SHA"),
                  "tension_edges": {"base": len(tb or []), "placebo": len(tp or []), "pairs_equal": tb == tp,
                                    "only_base": [p for p in tb or [] if p not in (tp or [])],
                                    "only_placebo": [p for p in tp or [] if p not in (tb or [])]},
                  "replay_misses": misses, "files": files, "equal": equal,
                  "verdict": "determinate" if equal and misses == 0 else "NOT determinate: stop and repair"}))
sys.exit(0 if equal and misses == 0 else 1)
P
exit
}
