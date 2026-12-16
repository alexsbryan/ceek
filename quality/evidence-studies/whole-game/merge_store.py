#!/usr/bin/env python3
"""merge_store.py SRC DST: append to the answer store DST every answer in SRC whose key DST does not hold.

An answer store is JSON lines keyed by prompt hash (asker::chat_key, embed_key). An answer recorded in a byte
copy of a corpus is the answer the corpus itself would be served for that key, so the copy's new answers can
join the corpus's store (whole-game, 2026-11-15: the tension judge run on tension-probe/, a reflink copy of
wg-base).

Refuses, writing nothing:
- a key SRC and DST both hold with different answers (a collision on a different answer would poison both
  graphs: a replay would serve whichever line it reads);
- after the append, DST's line count not equal to its count before plus the lines added.
Prints the counts and the keys added by port and phase, as JSON, for the read's record.
"""
import collections
import json
import sys

src, dst = sys.argv[1:3]


def lines(path):
    with open(path) as f:
        return [json.loads(l) for l in f if l.strip()]


have = collections.defaultdict(set)
dst_rows = lines(dst)
for r in dst_rows:
    have[r["key"]].add(json.dumps(r["answer"], sort_keys=True))
add, seen, conflicts = [], set(), []
for r in lines(src):
    a = json.dumps(r["answer"], sort_keys=True)
    if r["key"] in have:
        if a not in have[r["key"]]:
            conflicts.append(r["key"])
        continue
    if r["key"] in seen:
        continue
    seen.add(r["key"])
    add.append(r)
if conflicts:
    sys.exit(f"refused: {len(conflicts)} key(s) held by both stores with different answers, e.g. {conflicts[:3]}")
with open(dst, "a") as f:
    for r in add:
        f.write(json.dumps(r, separators=(",", ":")) + "\n")
after = len(lines(dst))
if after != len(dst_rows) + len(add):
    sys.exit(f"refused after append: {dst} has {after} lines, expected {len(dst_rows)} + {len(add)}")
by = collections.Counter(f'{r.get("port")}/{r.get("phase")}' for r in add)
print(json.dumps({"dst_before": len(dst_rows), "added": len(add), "dst_after": after, "added_by": by}))
