#!/bin/bash
# transcribe-all.sh : every YouTube recording in recordings.tsv through
# transcribe.sh, two at a time, at low priority; resumable (done ones are
# skipped). The ietf.org mp3 links (IETF 96-106) answer 404 since the audio
# moved to get.ietf.org/archive, which also answers 404 (2026-12-14).
Q=${Q:-$HOME/.svrnmesh/corpora-staging/ietf-quic}
H=$(cd "$(dirname "$0")" && pwd)
grep youtu "$Q/recordings.tsv" | cut -f1 | sort -t- -k2,2Vr | nice -n 15 xargs -P 2 -n 1 bash "$H/transcribe.sh"
echo "transcribe-all done: $(ls "$Q"/transcripts/*.json 2>/dev/null | wc -l) transcripts"
