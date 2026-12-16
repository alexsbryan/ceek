#!/bin/bash
# transcribe.sh <name> ... : the QUIC session recordings (recordings.tsv, from
# recordings.sh) as transcripts with who-spoke-when, made locally with the
# model kit's Parakeet TDT 0.6B v3 and Sortformer (nemo-speech, CPU). Audio
# comes from the ietf.org mp3, or YouTube's audio track (yt-dlp, the
# toolbox's Fedora package, with node as its JavaScript runtime: without one
# YouTube answered 403 after 13 sessions, 2026-12-15). No name: every
# recording not yet done.
# Writes $Q/audio/<name>.wav (16 kHz mono; deleted once transcribed unless
# KEEP_WAV=1) and $Q/transcripts/<name>.json (nemo-speech JSON, words with
# times and speakers) (notes.sh renders its turns).
set -u
Q=${Q:-$HOME/.svrnmesh/corpora-staging/ietf-quic}
K=${KIT:-$HOME/model-kit/transcribe}
mkdir -p "$Q/audio" "$Q/transcripts"
names=("$@"); [ ${#names[@]} -gt 0 ] || mapfile -t names < <(cut -f1 "$Q/recordings.tsv")
for name in "${names[@]}"; do
  [ -s "$Q/transcripts/$name.json" ] && continue
  url=$(awk -F'\t' -v n="$name" '$1 == n {print $3}' "$Q/recordings.tsv")
  [ -n "$url" ] || { echo "$name: no url in recordings.tsv" >&2; continue; }
  wav=$Q/audio/$name.wav; t0=$(date +%s)
  if [ ! -s "$wav" ]; then
    case $url in
      *youtu*)
        toolbox run -c sovereign-vulkan yt-dlp -q --no-update --no-playlist --js-runtimes "node:${NODE:-$HOME/.nvm/versions/node/v24.22.3/bin/node}" -f bestaudio -o "$Q/audio/$name.src" "$url" >/dev/null 2>"$Q/audio/$name.err" \
          || { echo "$name: yt-dlp failed: $(tail -1 "$Q/audio/$name.err")" >&2; continue; }
        src=$Q/audio/$name.src ;;
      *) curl -sfL -m 1800 -o "$Q/audio/$name.src" "$url" || { echo "$name: download failed: $url" >&2; continue; }
        src=$Q/audio/$name.src ;;
    esac
    ffmpeg -nostdin -loglevel error -y -i "$src" -ac 1 -ar 16000 "$wav" || { echo "$name: ffmpeg failed" >&2; continue; }
    rm -f "$src" "$Q/audio/$name.err"
  fi
  secs=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$wav" | cut -d. -f1)
  t1=$(date +%s)
  LD_LIBRARY_PATH=$K/nemo/lib "$K/nemo/bin/nemo-speech" transcribe "$wav" --model "$K/parakeet-tdt-0.6b-v3.q8_0.gguf" \
    --diarize --diar-model "$K/sortformer.gguf" --device cpu -f json --quiet -o "$Q/transcripts/$name.json.part" 2>"$Q/transcripts/$name.err" \
    || { echo "$name: nemo-speech failed: $(tail -2 "$Q/transcripts/$name.err")" >&2; continue; }
  mv "$Q/transcripts/$name.json.part" "$Q/transcripts/$name.json"
  [ "${KEEP_WAV:-0}" = 1 ] || rm -f "$wav"
  printf '%s\taudio %ss\tfetch %ss\ttranscribe %ss\n' "$name" "$secs" "$((t1 - t0))" "$(( $(date +%s) - t1 ))"
done
