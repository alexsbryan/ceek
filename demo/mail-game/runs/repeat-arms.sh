#!/bin/bash
# repeat-arms.sh : six near-repeat questions (keys/quicrepeat, each a part of
# an earlier chain answer), answered cold (rc1) and with the evidence notebook
# carried from the stopped chain run lc6, questions 1-6 (re1), side by side.
set -u
G=$(cd "$(dirname "$0")/.." && pwd); cd "$G"
export BOX=quicrepeat CONV_FIELDS="quic-notes=meeting" DOOR=http://127.0.0.1:28903/mcp SEARCH_DOOR=http://127.0.0.1:28902/mcp
export ASKER="the person asking, who works from this working group's whole public record (mailing list, minutes, meeting chat and session recording transcripts)"
cp runs/lc6.memory.jsonl runs/re1.memory.jsonl
cp runs/lc6.evidence.jsonl runs/re1.evidence.jsonl
MEMORY=0 bash desk/learn.sh rc1 1 2 3 4 5 6 > runs/rc1.arm.log 2>&1 &
EVIDENCE=1 MEMORY=1 MEMORY_KINDS="who where" MEMORY_DOCS=0 bash desk/learn.sh re1 1 2 3 4 5 6 > runs/re1.arm.log 2>&1 &
wait
echo "repeat arms done"
paste <(cut -f1,4 runs/rc1.learn.tsv) <(cut -f4 runs/re1.learn.tsv)
