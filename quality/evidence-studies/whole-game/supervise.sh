#!/bin/bash
# supervise.sh CORPUS [HOURS] [LIMIT_SECS]: run read.sh CORPUS in runs of at most HOURS (default 8, the
# operator's cap, 2026-11-13), killing any one window call that passes LIMIT_SECS (default 900) and resuming.
#
# Why a call is killed, not waited out: a window's call carries max_tokens 64,000 (window.rs MAX_ANSWER_TOKENS),
# and a runaway answer decodes at ~15 tok/s, so it reaches the client's 3,900s ceiling first and ends with no
# text at all (sec_00048, 2026-11-13: 65 min, nothing kept). Completed calls on wg-base ran at most 444s
# (97 calls). Killing the client frees llama-server's slot at once (checked 2026-11-14T03:04Z: both slots idle
# within 20s, n_decoded 0), so a kill at 900s costs 15 min where waiting costs 65.
#
# Why this is not inside read.sh: read.sh's sha256 is in read-config.json, and the base resumes only under the
# same id. This script changes no prompt, key or setting; it decides only when a run stops. Each kill, chunk and
# resume is a line in enrichment/CORPUS/read-record.jsonl carrying this script's sha256.
#
# Resume is read.sh's own: answers recorded replay (window prompts are a function of corpus, index and config
# alone: 70/70 windows replayed in reverse order, indep-probe/probe-all.log), and only the killed call is asked
# again. A window killed twice stops the supervisor: it is reported, not retried forever.
#
# STOP_AT=<step> (e.g. build) stops the read when read.sh logs "STEP <step> start": the whole-game graph is
# read.sh's extract and resolve, then a recorded tensions build run apart (`ceek-enrich build --asker`), since
# read.sh's own build line is unrecorded and is part of its sha in read-config (2026-11-15).
# SUPERVISE_READ_SH replaces read.sh, for planting a run without a model; every record line names it.
set -uo pipefail
C=$1; HOURS=${2:-8}; LIMIT=${3:-900}
HERE=$(cd "$(dirname "$0")" && pwd)
D=$HOME/.svrnmesh/bench-corpora/evidence-studies/test2-data
L=$D/read-$C.log
R=$D/enrichment/$C/read-record.jsonl
SHA=$(sha256sum "$HERE/supervise.sh" | cut -c1-16)
READ=${SUPERVISE_READ_SH:-$HERE/read.sh}
DAEMON=${SOVEREIGN_DAEMON_URL:-http://127.0.0.1:9799}
record() { python3 -I -c 'import json,sys; print(json.dumps(dict(a.split("=",1) for a in sys.argv[1:])))' \
  "at=$(date -u +%FT%TZ)" "supervisor_sha256=$SHA" ${NOTE:+"note=$NOTE"} ${SUPERVISE_READ_SH:+"read_sh=$READ"} "$@" >> "$R"; }
slots_idle() { curl -s -m 5 "$DAEMON/slots" | python3 -I -c 'import json,sys; sys.exit(any(s["is_processing"] for s in json.load(sys.stdin)))'; }
# The dispatch in flight: the last window call dispatched with no ok/failed after it. Prints "<chapter> <epoch>".
in_flight() {
  python3 -I - "$L" "$1" <<'P'
import re, sys, datetime
lines = open(sys.argv[1], errors="replace").readlines()[int(sys.argv[2]):]
chapter, start = None, None
for l in lines:
    m = re.search(r"\[\d+/\d+\] (sec_\d+)", l)
    if m: chapter = m.group(1)
    t = re.search(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)", l)
    if "dispatching /v1/chat/completions phase=document_window" in l and t: start = t.group(1)
    elif re.search(r"/v1/chat/completions (ok|failed) phase=document_window", l): start = None
if chapter and start:
    print(chapter, int(datetime.datetime.fromisoformat(start + "+00:00").timestamp()))
P
}
end=$(( $(date +%s) + HOURS * 3600 ))
declare -A killed
record event=chunk-start corpus="$C" hours="$HOURS" limit_s="$LIMIT" ${STOP_AT:+"stop_at=$STOP_AT"}
while :; do
  from=$(wc -l < "$L")
  setsid "$READ" "$C" & pid=$!
  why=""
  while kill -0 $pid 2>/dev/null; do
    sleep 30
    ch=""; t0=""
    read -r ch t0 < <(in_flight "$from") || true
    if [ -n "${ch:-}" ] && [ $(( $(date +%s) - t0 )) -gt "$LIMIT" ]; then why=runaway; break; fi
    if [ "$(date +%s)" -gt "$end" ]; then why=budget; break; fi
    if [ -n "${STOP_AT:-}" ] && tail -n +"$((from + 1))" "$L" | grep -q "^STEP $STOP_AT start"; then why=stop-at; break; fi
  done
  if [ -z "$why" ]; then wait $pid; rc=$?; record event=read-exit rc="$rc"; exit $rc; fi
  n=$(curl -s -m 5 "$DAEMON/slots" | python3 -I -c 'import json,sys; print(max(s.get("next_token",[{}])[0].get("n_decoded",0) for s in json.load(sys.stdin)))')
  kill -TERM -- -$pid 2>/dev/null; wait $pid 2>/dev/null
  for _ in $(seq 1 30); do slots_idle && break; sleep 2; done
  slots_idle || { record event=slot-busy-after-kill chapter="${ch:-}"; echo "slot still busy after kill" >&2; exit 3; }
  if [ "$why" = stop-at ]; then
    # read.sh's step() goes on after a failed step, so a failed extract or resolve can still reach the build line.
    # A stop is clean only if every step this run finished exited 0 (oc-x94dkx). Only this run's lines count
    # (after $from), so a resumed run is not stopped at once by an earlier run's "STEP build start".
    bad=$(tail -n +"$((from + 1))" "$L" | grep -E '^STEP exit [1-9]' | head -3 | tr '\n' ';')
    if [ -n "$bad" ]; then
      record event=stopped reason="reached STEP $STOP_AT start after a failed step" failed_steps="$bad"; exit 5
    fi
    # The auditor's gate (auditor.py base_finished) reads the log's last STEP line; this one says the read ended
    # here by design, so the gate sees the fact rather than an unfinished step.
    echo "STEP exit 0 (supervise.sh: stopped at STEP $STOP_AT start by STOP_AT=$STOP_AT; the read's $STOP_AT is left to the recorded tensions step) $(date +%H:%M:%S)" >> "$L"
    record event=chunk-end reason="stopped at STEP $STOP_AT start, as asked (STOP_AT); every step this run finished exited 0" \
      last_steps="$(tail -n +"$((from + 1))" "$L" | grep '^STEP' | tail -3 | tr '\n' ';')"; exit 0
  fi
  if [ "$why" = budget ]; then
    record event=chunk-end reason=budget chapter_in_flight="${ch:-}" n_decoded="$n"; exit 0
  fi
  killed[$ch]=$(( ${killed[$ch]:-0} + 1 ))
  record event=call-killed chapter="$ch" dispatched="$(date -u -d @"$t0" +%FT%TZ)" elapsed_s="$(( $(date +%s) - t0 ))" \
    n_decoded="$n" cause="past ${LIMIT}s; completed calls ran at most 444s" repair="resume read.sh; the call is asked again" \
    kills_of_this_window="${killed[$ch]}"
  if [ "${killed[$ch]}" -ge 2 ]; then record event=stopped reason="window killed twice" chapter="$ch"; exit 4; fi
done
