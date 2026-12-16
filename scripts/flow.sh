#!/usr/bin/env bash
# HUMAN-flow's run with the operator's part cut to judging (the port-flow
# row; check `flow`; LIFT_PLAN §0 bar 5's "one real question").
#
#   scripts/flow.sh            judge (re-judges a run already made)
#   scripts/flow.sh --run      always run fresh
#   scripts/flow.sh --essence  print the essence this host would run
#
# quality/flow/questions.toml names the corpus and the `chosen` question.
# A fresh ceek-serve on the flow's own data root ($WORK/svrnmesh) installs the
# corpus from source through POST /oicp/v1/corpus/install (`recipe_toml` = the
# corpus's recipe.toml cut at its `[prebuilt]` table), polls
# /oicp/v1/corpus/progress to `complete`, and asks one /v1/knowledge/search
# that must answer with hits. The question is then asked twice, with the same flags:
#
#   port  target/debug/dr deep-research <q> --search-source corpus --corpora <corpus>
#   svrn  $SVRN_BIN deep-research <q> ... (default `sovereign` on PATH, as dr-drill.sh)
#
# Both run on dr-drill.sh's drill-owned config shape at $WORK/svrnmesh
# (SVRNMESH_DATA_DIR), which is also ceek-serve's --data-dir: the DR's corpus
# source reads the indexes under SetupConfig's directory, so the corpus
# ceek-serve installed is the corpus both sides search, and neither side reads
# or writes ~/.svrnmesh. Draft and embed are this script's to name, never
# defaulted downstream: FLOW_DRAFT (default deepseek-flash, checked against
# the model service's /v1/models; absent -> 3) and FLOW_EMBED (default
# qwen-embedding-0.6b), over SOVEREIGN_DAEMON_URL (default localhost:9741).
#
# Every quote a report cites (a "..." or “...” span of two words or more in
# the report's body; not its Sources, Verification, Not evaluated, Searched
# but absent or No evidence fetched sections) is sent as a unit to the
# port's POST /oicp/v1/verify (tier checker, the corpus, the paragraph as
# context), and to the port's POST /oicp/v1/align against the corpus. Align
# decides whether the quote is the corpus's text: `aligned` (its best
# alignment's differences are shown, for the reader), `nowhere`, or not
# judged. Verify's verdicts are shown and never gate: verify judges claims,
# and a quoted fragment is not one (run 20261022T163906: 19 of the 21
# quotes it flagged across both reports were verbatim essay text). Before the DR runs, ceek-serve's sentence index must have drained
# (`sentences_pending` 0 on a sentence search) and verify must read the
# corpus (no `corpora_unavailable`): a corpus verify cannot read could only
# give could-not-judge, so a fresh run is not spent on it (3); a re-judge,
# whose runs are made, writes the packet anyway.
#
# target/flow/<stamp>/packet.md: the question and its judge line, the two
# reports, each quote's verdict, the claims verify flags (contradicted,
# unsupported), each report's anchor and trap hits from questions.toml (shown,
# never gating; a trap hit is a sentence naming a trap's names, for the judge
# to read), the wall time per side, and LIFT_PLAN §0's five bar commands with
# their exit codes. Model tokens are not recorded: neither the DR run dirs nor
# the daemon's logs carry them, and counting is not added to lifted code.
# Bars 4 and 5 (zoracite-compare.sh, dr-drill.sh --compare) are run only when
# a stamp of theirs matches their --essence, i.e. when they re-judge; a fresh
# fly is ~37 min a flight set and is theirs to run, so without a matching
# stamp the bar is recorded `never ran` with the reason.
#
# Exit 0 when both runs finish and every quote the port's report cites
# aligns to the corpus. 1 = a run did not finish, or a port quote aligns
# nowhere (the packet lists each such quote for both sides). 3 = could not
# judge: a tool or model absent, the install refused or failed, the search
# answered nothing, verify cannot read the corpus, align could not judge a
# port quote, or the port's report cites none.
#
# A plant (re-judge only; it never runs the DRs): FLOW_PLANT="<quote>" makes
# the port's cited quotes that one quote, and FLOW_PLANT_CORPUS=<id> makes
# verify and align read that corpus instead (an id not installed is a
# corpus they cannot read). A plant watches the exit's branch, not the run:
# svrn's quotes and the five bars are not judged (`never ran: a plant`), and
# the packet and verify.json go to <stamp>/plant/, leaving the stamp's own alone.
#
# As dr-drill.sh keys its drill, a stamp under target/flow/ whose `essence`
# matches — sha256 of dr, the svrn binary, ceek-serve, the config root,
# questions.toml and the corpus recipe — is judged again (verify, packet,
# bars) instead of run again; the stderr line says which path ran.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ROOT="$PWD"

case "$*" in
    "") RUN=0 ;;
    --run) RUN=1 ;;
    --essence) RUN=essence ;;
    *) echo "usage: scripts/flow.sh [--run | --essence]" >&2; exit 2 ;;
esac

QUESTIONS="$ROOT/quality/flow/questions.toml"
read_q() { python3 - "$QUESTIONS" "$1" <<'PY'
import sys, tomllib
t = tomllib.load(open(sys.argv[1], "rb"))
q = next((q for q in t["question"] if q["id"] == t["chosen"]), None)
if q is None:
    sys.exit(1)
print({"corpus": t["corpus"], "id": q["id"], "text": q["text"]}[sys.argv[2]])
PY
}
CORPUS=$(read_q corpus) && QID=$(read_q id) && QTEXT=$(read_q text) || {
    echo "flow: could not judge — $QUESTIONS names no \`chosen\` question" >&2; exit 3; }
RECIPE="$ROOT/crates/corpus-engine-recipes/$CORPUS/recipe.toml"
[ -f "$RECIPE" ] || { echo "flow: could not judge — no recipe for \`$CORPUS\` at $RECIPE" >&2; exit 3; }

DAEMON="${SOVEREIGN_DAEMON_URL:-http://localhost:9741}"
DRAFT="${FLOW_DRAFT:-deepseek-flash}"
EMBED="${FLOW_EMBED:-qwen-embedding-0.6b}"
curl -s -m 10 "$DAEMON/v1/models" | python3 -c 'import json,sys; sys.exit(0 if sys.argv[1] in [m["id"] for m in json.load(sys.stdin)["data"]] else 1)' "$DRAFT" 2>/dev/null || {
    echo "flow: could not judge — the model service at $DAEMON does not answer or does not list draft model \`$DRAFT\` (set SOVEREIGN_DAEMON_URL / FLOW_DRAFT)" >&2; exit 3; }
SVRN_BIN="${SVRN_BIN:-$(command -v sovereign || true)}"
[ -n "$SVRN_BIN" ] && [ -x "$SVRN_BIN" ] || {
    echo "flow: could not judge — no svrn binary (set SVRN_BIN, or put sovereign on PATH)" >&2; exit 3; }

echo "flow: building dr and ceek-serve" >&2
# Without the caller's CARGO_INCREMENTAL, so the essence is the same from any shell (dr-drill.sh).
env -u CARGO_INCREMENTAL cargo build -p sovereign-core --bin dr -p ceek-serve --bin ceek-serve >/dev/null 2>&1 || {
    echo "flow: could not judge — cargo build of dr / ceek-serve failed" >&2; exit 3; }
PORT_BIN="$ROOT/target/debug/dr"
SERVE_BIN="$ROOT/target/debug/ceek-serve"

CONFIG="mcp_servers = []

[models]
primary = \"/flow/$DRAFT.gguf\"
embed = \"/flow/$EMBED.gguf\"

[daemon]
loopback = \"owner\"
client_port = ${DAEMON##*:}"

sha() { shasum -a 256 "$@" | awk '{print $1}'; }
SVRN_REAL=$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$SVRN_BIN")
ESSENCE=$( { echo "dr $(sha "$PORT_BIN")"; echo "svrn $(sha "$SVRN_REAL")"; echo "ceek-serve $(sha "$SERVE_BIN")"
             echo "config $(printf '%s\n' "$CONFIG" | sha)"; echo "questions $(sha "$QUESTIONS")"
             echo "recipe $(sha "$RECIPE")"; } | sha )
[ "$RUN" = essence ] && { echo "$ESSENCE"; exit 0; }

BASE_DIR="$ROOT/target/flow"
WORK=""
if [ "$RUN" = 0 ]; then
    for s in $(ls -1d "$BASE_DIR"/2*/ 2>/dev/null | LC_ALL=C sort -r); do
        s="${s%/}"
        [ "$(cat "$s/essence" 2>/dev/null)" = "$ESSENCE" ] && { WORK="$s"; break; }
    done
fi
if [ -n "${FLOW_PLANT:-}${FLOW_PLANT_CORPUS:-}" ] && [ -z "$WORK" ]; then
    echo "flow: could not judge — a plant re-judges a stamp, and none has essence $ESSENCE" >&2; exit 3
fi
if [ -n "$WORK" ]; then
    echo "flow: re-judging run $WORK (essence $ESSENCE matches; --run to run fresh)" >&2
else
    WORK="$BASE_DIR/$(date +%Y%m%dT%H%M%S)"
    echo "flow: running fresh into $WORK (essence $ESSENCE$([ "$RUN" = 1 ] && echo ", --run" || echo ", no run has it"))" >&2
    RUN=1
fi
DATA="$WORK/svrnmesh"
mkdir -p "$DATA"
printf '%s\n' "$CONFIG" > "$DATA/config.toml"
echo "flow: question \`$QID\` over \`$CORPUS\`; draft = $DRAFT, embed = $EMBED, daemon = $DAEMON (config $DATA/config.toml)" >&2

PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
ORIGIN="http://127.0.0.1:$PORT"
SVRNMESH_DATA_DIR="$DATA" SOVEREIGN_DAEMON_URL="$DAEMON" SOVEREIGN_CLIENT_TOKEN= \
    "$SERVE_BIN" --bind "127.0.0.1:$PORT" --data-dir "$DATA" --embed-model "$EMBED" \
    >>"$WORK/ceek-serve.log" 2>&1 &
PID=$!
trap 'kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null' EXIT
up=0
for _ in $(seq 1 60); do
    kill -0 "$PID" 2>/dev/null || break
    curl -s -f -m 2 -o /dev/null "$ORIGIN/oicp/v1/capabilities" && { up=1; break; }
    sleep 0.5
done
[ "$up" = 1 ] || { echo "flow: could not judge — ceek-serve did not come up on $ORIGIN ($WORK/ceek-serve.log)" >&2; exit 3; }
echo "flow: ceek-serve = $SERVE_BIN at $ORIGIN, data = $DATA (log $WORK/ceek-serve.log)" >&2

post() {   # post <path> <body-file> <out-file> -> prints the status
    curl -s -m "${4:-120}" -o "$3" -w '%{http_code}' -H 'content-type: application/json' --data-binary @"$2" "$ORIGIN$1"
}

if [ "$RUN" = 1 ]; then
    # From source: the recipe less its [prebuilt] table, so the engine runs the
    # [acquire] the anchors were checked against (the prebuilt starter holds
    # Nos. 1, 10, 51 and no texts, so verify reads nothing; stamp 20261022T163531).
    python3 -c 'import json,sys; r=open(sys.argv[2]).read(); i=r.find("\n[prebuilt]"); print(json.dumps({"corpus_id": sys.argv[1], "recipe_toml": r if i < 0 else r[:i + 1]}))' "$CORPUS" "$RECIPE" > "$WORK/install.request.json"
    status=$(post /oicp/v1/corpus/install "$WORK/install.request.json" "$WORK/install.json")
    case "$status" in
        2??) echo "flow: install answered $status: $(cat "$WORK/install.json")" >&2 ;;
        *) echo "flow: could not judge — install refused: $status $(cat "$WORK/install.json")" >&2; exit 3 ;;
    esac
    phase=""
    for _ in $(seq 1 "${FLOW_INSTALL_POLLS:-900}"); do
        curl -s -m 10 -o "$WORK/progress.json" "$ORIGIN/oicp/v1/corpus/progress"
        phase=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("progress",{}).get(sys.argv[2],{}).get("phase",""))' "$WORK/progress.json" "$CORPUS" 2>/dev/null)
        case "$phase" in complete|failed) break ;; esac
        sleep 2
    done
    [ "$phase" = complete ] || {
        echo "flow: could not judge — the install ended at phase \`${phase:-none}\`: $(cat "$WORK/progress.json")" >&2; exit 3; }
    echo "flow: install complete: $(cat "$WORK/progress.json")" >&2
fi

python3 -c 'import json,sys; print(json.dumps({"query_text": sys.argv[1], "corpora": [sys.argv[2]], "limit": 3}))' "$QTEXT" "$CORPUS" > "$WORK/search.request.json"
status=$(post /v1/knowledge/search "$WORK/search.request.json" "$WORK/search.json")
hits=$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1])).get("results",[])))' "$WORK/search.json" 2>/dev/null || echo 0)
[ "$status" = 200 ] && [ "$hits" -gt 0 ] || {
    echo "flow: could not judge — /v1/knowledge/search answered $status with $hits hits ($WORK/search.json)" >&2; exit 3; }
echo "flow: /v1/knowledge/search answered $hits hits" >&2

# Verify reads the sentence index, which embeds after the install returns
# (ceek-serve's log: "the install returned; indexing its sentences").
python3 -c 'import json,sys; print(json.dumps({"query_text": "x", "corpora": [sys.argv[1]], "limit": 1, "granularity": "sentence"}))' "$CORPUS" > "$WORK/sentences.request.json"
pending=""
for _ in $(seq 1 "${FLOW_SENTENCE_POLLS:-360}"); do
    post /v1/knowledge/search "$WORK/sentences.request.json" "$WORK/sentences.json" >/dev/null
    pending=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("sentences_pending", 0))' "$WORK/sentences.json" 2>/dev/null)
    [ "$pending" = 0 ] && break
    sleep 5
done
[ "$pending" = 0 ] || { echo "flow: could not judge — the sentence index still has ${pending:-?} sentences pending" >&2; exit 3; }
python3 -c 'import json,sys; print(json.dumps({"unit": sys.argv[1], "corpora": [sys.argv[2]], "tier": "checker"}))' "$QTEXT" "$CORPUS" > "$WORK/verify-probe.request.json"
status=$(post /oicp/v1/verify "$WORK/verify-probe.request.json" "$WORK/verify-probe.json" 300)
# A body that does not parse is unread, never read: until 2026-10-22 this
# parse was an f-string Python 3.13 refused, its stderr went to /dev/null,
# and an unreadable corpus passed (stamp 20261022T161301).
unread=$(python3 -c 'import json,sys; print("; ".join("%s: %s" % (u["corpus_id"], u["reason"]) for u in json.load(open(sys.argv[1])).get("corpora_unavailable", [])))' "$WORK/verify-probe.json") || unread="the reply did not parse"
if [ "$status" = 200 ] && [ -z "$unread" ]; then
    echo "flow: verify reads \`$CORPUS\`" >&2
elif [ "$RUN" = 1 ]; then
    echo "flow: could not judge — /oicp/v1/verify answered $status and cannot read the corpus (${unread:-$(cat "$WORK/verify-probe.json")}); every quote would be could-not-judge, so the runs are not spent" >&2; exit 3
else
    echo "flow: verify answered $status and cannot read the corpus (${unread:-?}); the runs are already made, so the packet is written and the quotes are not judged" >&2
fi

ask() {   # ask <side> <bin>
    local side="$1" bin="$2" t0 t1
    mkdir -p "$WORK/$side/runs"
    echo "=== $side: deep-research ===" >&2
    t0=$(python3 -c 'import time; print(time.time())')
    # As dr-drill.sh: the dr.log shows the audit's judge calls.
    RUST_LOG="${RUST_LOG:-dr=info,sovereign_core::egress=debug,deep_research=debug}" \
    SVRNMESH_DATA_DIR="$DATA" SOVEREIGN_DAEMON_URL="$DAEMON" \
        "$bin" deep-research "$QTEXT" --search-source corpus --corpora "$CORPUS" --run-dir "$WORK/$side/runs" \
        >"$WORK/$side/dr.log" 2>&1
    echo $? > "$WORK/$side/exit"
    t1=$(python3 -c 'import time; print(time.time())')
    python3 -c 'import sys; print(round(float(sys.argv[2]) - float(sys.argv[1]), 1))' "$t0" "$t1" > "$WORK/$side/wall_s"
    echo "flow: $side exit $(cat "$WORK/$side/exit") in $(cat "$WORK/$side/wall_s") s ($WORK/$side/dr.log)" >&2
}
if [ "$RUN" = 1 ]; then
    ask port "$PORT_BIN"
    ask svrn "$SVRN_BIN"
    echo "$ESSENCE" > "$WORK/essence"
fi

OUT="$WORK"
[ -n "${FLOW_PLANT:-}${FLOW_PLANT_CORPUS:-}" ] && { OUT="$WORK/plant"; echo "flow: plant: quote \`${FLOW_PLANT:-as the report cites}\`, corpus \`${FLOW_PLANT_CORPUS:-$CORPUS}\` -> $OUT" >&2; }

# LIFT_PLAN §0's five bars, each its exit code and log.
mkdir -p "$OUT/bars"
bar() {   # bar <n> <command...>
    local n="$1"; shift
    "$@" > "$OUT/bars/$n.log" 2>&1; echo $? > "$OUT/bars/$n.exit"
    echo "flow: bar $n \`$*\` exit $(cat "$OUT/bars/$n.exit")" >&2
}
stamped() {   # stamped <dir> <essence-command...>: a stamp under <dir> has the essence
    local dir="$1" e; shift
    e=$("$@" 2>/dev/null | tail -1) || return 1
    grep -lqx "$e" "$dir"/*/essence 2>/dev/null
}
if [ "$OUT" != "$WORK" ]; then
    for n in 1 2 3 4 5; do echo "never ran: a plant" > "$OUT/bars/$n.never"; done
else
bar 1 cargo xtask gate
bar 2 python3 scripts/port_census.py --check
bar 3 python3 scripts/port_census.py --check-diffs
if stamped "$ROOT/target/zoracite-compare" scripts/zoracite-compare.sh --essence; then bar 4 scripts/zoracite-compare.sh
else echo "never ran: no target/zoracite-compare stamp has this host's essence; scripts/zoracite-compare.sh would run fresh" > "$OUT/bars/4.never"; fi
if stamped "$ROOT/target/dr-drill" scripts/dr-drill.sh --essence; then bar 5 scripts/dr-drill.sh --compare
else echo "never ran: no target/dr-drill stamp has this host's essence; scripts/dr-drill.sh --compare would fly fresh (~37 min a flight set)" > "$OUT/bars/5.never"; fi
fi

python3 - "$WORK" "$ORIGIN" "$QUESTIONS" "$SVRN_BIN" "$SVRN_REAL" "$OUT" "${FLOW_PLANT:-}" "${FLOW_PLANT_CORPUS:-}" <<'PY'
import glob, json, os, re, sys, time, tomllib, urllib.request, urllib.error
work, origin, questions, svrn_bin, svrn_real, out, plant, plant_corpus = sys.argv[1:9]
t = tomllib.load(open(questions, "rb"))
corpus = plant_corpus or t["corpus"]
q = next(q for q in t["question"] if q["id"] == t["chosen"])
SIDES = ("port", "svrn")
CUT = ("Sources", "Verification", "Not evaluated", "Searched but absent", "No evidence fetched")

def report_path(side):
    runs = sorted(glob.glob(os.path.join(work, side, "runs", "dr-*", "report.md")))
    return runs[-1] if runs else None

def body(text):
    """The report's body: every section but the cut ones, less the title line."""
    out, keep = [], True
    for i, line in enumerate(text.splitlines()):
        if line.startswith("## "):
            keep = line[3:].strip() not in CUT
        if keep and i > 0:
            out.append(line)
    return "\n".join(out)

QUOTE = re.compile(r'"([^"\n]+)"|“([^”\n]+)”')
def quotes(text):
    seen, out = set(), []
    for para in body(text).split("\n"):
        for m in QUOTE.finditer(para):
            qt = (m.group(1) or m.group(2)).strip()
            if len(qt.split()) >= 2 and qt not in seen:
                seen.add(qt)
                out.append((qt, para.strip()))
    return out

def post(path, body):
    req = json.dumps(body).encode()
    for _ in range(6):
        r = urllib.request.Request(origin + path, data=req, headers={"content-type": "application/json"})
        try:
            with urllib.request.urlopen(r, timeout=600) as resp:
                return resp.status, json.load(resp)
        except urllib.error.HTTPError as e:
            if e.code == 503:
                time.sleep(int(e.headers.get("Retry-After") or 5))
                continue
            return e.code, {"error": e.read().decode(errors="replace")}
        except Exception as e:
            return 0, {"error": str(e)}
    return 503, {"error": "shed six times"}

verify = lambda unit, context: post("/oicp/v1/verify", {"unit": unit, "context": context, "corpora": [corpus], "tier": "checker"})

def align(quote):
    """aligned | nowhere | not judged, what align said, and its reply, for one quote."""
    status, resp = post("/oicp/v1/align", {"quote": quote, "corpora": [corpus], "limit": 1, "context": 0})
    if status != 200:
        return "not judged", f"align answered {status}", resp
    if resp.get("corpora_unavailable"):
        return "not judged", "align cannot read " + "; ".join(f"{u['corpus_id']}: {u['reason']}" for u in resp["corpora_unavailable"]), resp
    if not resp.get("alignments"):
        return "nowhere", "align: nowhere in the corpus", resp
    a = resp["alignments"][0]
    kinds = sorted({d["kind"] for d in a["differences"]})
    where = f"{a['span']['start']}..{a['span']['end']}"
    if kinds:
        return "aligned", f"align: at {where} with {', '.join(kinds)} (coverage {a['coverage']:.2f})", resp
    return "aligned", f"align: verbatim at {where}", resp

def outcome(status, resp):
    """supported | flagged | not judged, and why, for one quote."""
    if status != 200:
        return "not judged", f"verify answered {status}"
    kinds = [c["verdict"]["kind"] for c in resp.get("claims", [])]
    if not kinds:
        return "not judged", "no claim"
    if any(k in ("contradicted", "unsupported") for k in kinds):
        return "flagged", ", ".join(kinds)
    if all(k == "supported" for k in kinds):
        return "supported", ", ".join(kinds)
    why = [c["verdict"].get("reason") or c["rung"] for c in resp["claims"] if c["verdict"]["kind"] != "supported"]
    return "not judged", ", ".join(kinds) + " (" + "; ".join(why) + ")"

norm = lambda s: re.sub(r"\s+", " ", re.sub(r"[\"“”’'`*_]", "", s)).lower().strip()
STOP = {"Papers", "Federalist", "No", "Nos", "The"}
def trap_terms(trap):
    names = {w.strip("(),.:") for w in trap.split()[1:] if w[:1].isupper()} - STOP
    return sorted(names), re.findall(r"\b\d+\b", trap)

def sentences(text):
    return [s.strip() for s in re.split(r"(?<=[.!?])\s+", body(text).replace("\n", " ")) if s.strip()]

sides = {}
for side in SIDES:
    rp = report_path(side)
    d = {"report": rp, "exit": open(os.path.join(work, side, "exit")).read().strip() if os.path.exists(os.path.join(work, side, "exit")) else "never ran",
         "wall_s": open(os.path.join(work, side, "wall_s")).read().strip() if os.path.exists(os.path.join(work, side, "wall_s")) else "-"}
    text = open(rp).read() if rp else ""
    d["text"] = text
    d["quotes"] = []
    planted = bool(plant or plant_corpus)
    cited = ([(plant, plant)] if plant else quotes(text)) if side == "port" else ([] if planted else quotes(text))
    for qt, ctx in cited:
        status, resp = verify(qt, ctx)
        verdict, why = outcome(status, resp)
        found, said, aresp = align(qt)
        d["quotes"].append({"quote": qt, "context": ctx, "outcome": found, "align_why": said, "align": aresp,
                            "verify": verdict, "verify_why": why, "verify_status": status, "verify_response": resp})
    n = norm(text)
    d["anchors"] = [{"essay": a["essay"], "text": a["text"], "hit": norm(a["text"]) in n} for a in q["anchors"]]
    d["traps"] = []
    sents = sentences(text)
    for trap in q.get("traps", []):
        names, nums = trap_terms(trap)
        hit = [s for s in sents if any(nm in s for nm in names) and (not nums or any(re.search(rf"\b{x}\b", s) for x in nums))]
        d["traps"].append({"trap": trap, "names": names, "numbers": nums, "sentences": hit})
    sides[side] = d
json.dump({s: {k: v for k, v in d.items() if k != "text"} for s, d in sides.items()},
          open(os.path.join(out, "verify.json"), "w"), indent=2)

def bar(n):
    p = os.path.join(out, "bars", f"{n}.never")
    if os.path.exists(p):
        return "never ran", open(p).read().strip()
    log = os.path.join(out, "bars", f"{n}.log")
    tail = [l.rstrip() for l in open(log)][-1:] if os.path.exists(log) else []
    return open(os.path.join(out, "bars", f"{n}.exit")).read().strip(), (tail[0] if tail else "")
BARS = [(1, "cargo xtask gate"), (2, "python3 scripts/port_census.py --check"),
        (3, "python3 scripts/port_census.py --check-diffs"), (4, "scripts/zoracite-compare.sh"),
        (5, "scripts/dr-drill.sh --compare")]

P = []
P.append(f"# The flow packet — `{q['id']}` over `{corpus}`\n")
if plant or plant_corpus:
    P.append(f"**PLANT.** port quotes = {json.dumps(plant) if plant else 'the report\'s'}; corpus read = `{corpus}`. Not the run's packet.\n")
P.append(f"**Question.** {q['text']}\n")
P.append(f"**Judge by.** {q['judge']}\n")
P.append(f"Run dir `{work}`. port = `target/debug/dr`; svrn = `{svrn_bin}` -> `{svrn_real}`. "
         "Model tokens: not recorded (neither the DR run dirs nor the daemon's logs carry them, "
         "and counting is not added to lifted code).\n")
P.append("| | port | svrn |\n|---|---|---|")
row = lambda label, f: P.append(f"| {label} | {f(sides['port'])} | {f(sides['svrn'])} |")
row("exit", lambda d: d["exit"])
row("wall time (s)", lambda d: d["wall_s"])
row("report", lambda d: f"`{os.path.relpath(d['report'], work)}`" if d["report"] else "none")
row("quotes cited", lambda d: len(d["quotes"]))
for o in ("aligned", "nowhere", "not judged"):
    row(f"quotes align: {o}", lambda d, o=o: sum(x["outcome"] == o for x in d["quotes"]))
row("of them aligned verbatim", lambda d: sum(x["outcome"] == "aligned" and x["align_why"].startswith("align: verbatim") for x in d["quotes"]))
for o in ("supported", "flagged", "not judged"):
    row(f"quotes verify: {o} (shown, never gating)", lambda d, o=o: sum(x["verify"] == o for x in d["quotes"]))
row("anchors hit", lambda d: f"{sum(a['hit'] for a in d['anchors'])} of {len(d['anchors'])}")
row("trap sentences", lambda d: sum(len(x["sentences"]) for x in d["traps"]))
P.append("")
P.append("## Quotes that align nowhere in the corpus\n")
for side in SIDES:
    nw = [x["quote"] for x in sides[side]["quotes"] if x["outcome"] == "nowhere"]
    P.append(f"- {side}: " + ("none" if not nw else " | ".join(f'"{q}"' for q in nw)))
P.append("")
P.append("## LIFT_PLAN §0's five bars\n\n| bar | command | exit | last line |\n|---|---|---|---|")
for n, cmd in BARS:
    code, last = bar(n)
    P.append(f"| {n} | `{cmd}` | {code} | {last.replace('|', '/')[:160]} |")
P.append("")
for side in SIDES:
    d = sides[side]
    P.append(f"## {side}: anchors (shown, never gating)\n")
    for a in d["anchors"]:
        P.append(f"- [{'x' if a['hit'] else ' '}] No. {a['essay']}: \"{a['text']}\"")
    P.append(f"\n## {side}: traps (sentences naming a trap's names, for the judge to read)\n")
    for x in d["traps"]:
        P.append(f"- {x['trap']} — names {', '.join(x['names']) or 'none'}{'; numbers ' + ', '.join(x['numbers']) if x['numbers'] else ''}: {len(x['sentences'])} sentence(s)")
        for s in x["sentences"]:
            P.append(f"  - {s}")
    P.append(f"\n## {side}: claims verify flags (shown, never gating)\n")
    vf = [x for x in d["quotes"] if x["verify"] == "flagged"]
    P.extend(f"- \"{x['quote']}\" — verify: {x['verify_why']}; {x['align_why']}" for x in vf)
    if not vf:
        P.append("- none")
    P.append(f"\n## {side}: every quote through the port's /oicp/v1/align (gating) and /oicp/v1/verify (shown)\n")
    if not d["quotes"]:
        P.append("- the report cites no quote")
    for x in d["quotes"]:
        mark = {"aligned": "aligned", "nowhere": "**ALIGNS NOWHERE**", "not judged": "not judged"}[x["outcome"]]
        P.append(f"- {mark} — \"{x['quote']}\" — {x['align_why']}; verify: {x['verify']} ({x['verify_why']})")
    P.append("")
for side in SIDES:
    d = sides[side]
    P.append(f"---\n\n# The {side} report\n")
    P.append(d["text"] if d["text"] else f"(no report.md; exit {d['exit']}, log `{side}/dr.log`)")
    P.append("")
open(os.path.join(out, "packet.md"), "w").write("\n".join(P))
print(f"packet: {os.path.join(out, 'packet.md')}")
print("\n".join(P[: P.index("## port: anchors (shown, never gating)\n")]))

port = sides["port"]
if any(sides[s]["exit"] != "0" or not sides[s]["report"] for s in SIDES):
    print("flow: a run did not finish: " + ", ".join(f"{s} exit {sides[s]['exit']}" for s in SIDES))
    sys.exit(1)
nowhere = [x["quote"] for x in port["quotes"] if x["outcome"] == "nowhere"]
if nowhere:
    print(f"flow: {len(nowhere)} of the port's quotes align nowhere in `{corpus}`: " + " | ".join(nowhere))
    sys.exit(1)
unjudged = [x for x in port["quotes"] if x["outcome"] == "not judged"]
if not port["quotes"] or unjudged:
    print("flow: could not judge — " + ("the port's report cites no quote" if not port["quotes"]
          else f"align did not judge {len(unjudged)} of the port's {len(port['quotes'])} quotes ({unjudged[0]['align_why']})"))
    sys.exit(3)
verbatim = sum(x["align_why"].startswith("align: verbatim") for x in port["quotes"])
print(f"flow: both runs finished; all {len(port['quotes'])} of the port's quotes align to `{corpus}` ({verbatim} verbatim, the rest with the differences the packet lists)")
PY
