#!/bin/bash
# recordings.sh : the QUIC working group's session recordings, as listed by
# the datatracker (documents recording-<meeting>-quic-<n>), with their
# YouTube links. Writes $Q/recordings.tsv: name, meeting, url.
set -u
Q=${Q:-$HOME/.svrnmesh/corpora-staging/ietf-quic}
off=0; : > "$Q/recordings.tsv"
while :; do
  page=$(curl -s -m 60 "https://datatracker.ietf.org/api/v1/doc/document/?name__contains=-quic-&name__startswith=recording-&limit=100&offset=$off&format=json")
  jq -r '.objects[] | select(.name | test("^recording-[^-]+(-[0-9]{4}-quic-[0-9]+)?-quic-[0-9]+$") or test("^recording-[0-9]+-quic-[0-9]+$") or test("^recording-interim-[0-9]{4}-quic-[0-9]+")) | [.name, (.name | sub("^recording-"; "") | sub("-quic-[0-9]+$"; "")), (.external_url // "")] | @tsv' <<<"$page" >> "$Q/recordings.tsv"
  next=$(jq -r '.meta.next // empty' <<<"$page"); [ -n "$next" ] || break
  off=$((off + 100))
done
sort -u -o "$Q/recordings.tsv" "$Q/recordings.tsv"
echo "$(wc -l < "$Q/recordings.tsv") recordings, $(grep -c youtu "$Q/recordings.tsv") on YouTube"
cut -f2 "$Q/recordings.tsv" | sort -V | uniq -c | tr '\n' ' '; echo
