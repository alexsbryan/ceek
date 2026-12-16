# What is measured

Three claims in [WHAT_IS_DIFFERENT.md](WHAT_IS_DIFFERENT.md) now have a bench
and a red line. The rest are still statements; this page says which is which,
and what the measurements found.

## 1. The layers are the corpus

The check reads an index's `documents/`, `chunks/` and `embeddings/` with
DuckDB and no CEC, and checks the joins, the hashes and the spans:

```sh
python3 scripts/layers_check.py <index-dir>
python3 scripts/layers_check.py --repo <published-repo>
```

On the capstone (`quality/layers/runs/2026-10-29/capstone.json`):

| | |
|---|---|
| documents / chunks / embeddings | 85 / 1,624 / 1,624 |
| text bytes | 1,164,068 |
| chunks with no document / no embedding | 0 / 0 |
| wrong embedding dimensions | 0 (1024) |
| documents whose text does not hash | 0 |
| placed chunks / unplaced | 1,624 / 0 |
| span mismatches | 0 |

On the SEP estate (`quality/layers/runs/2026-10-29/sep.json`):

| | |
|---|---|
| documents / chunks / embeddings | 182,515 / 187,967 / 187,777 |
| text bytes | 132,443,874 |
| chunks with no document / no embedding | 0 / 0 |
| wrong embedding dimensions | 0 (1024) |
| documents whose text does not hash | 0 |
| placed chunks / unplaced | 187,967 / 0 |
| span mismatches | 0 |

The install proof is `cargo test -p corpus-engine --test main
install_layers_e2e`: a clean install from the layers makes **0 embed calls**,
keeps the chunk ids, gives the same FTS hits, reads the text back, and the
installed text aligns a verbatim quote and does not align a fabricated one.

The clean-room (`quality/layers/runs/2026-10-29/clean-room.json`): install the
published capstone repo into a fresh data root with
`SOVEREIGN_DAEMON_URL=http://127.0.0.1:9` (a dead port). It succeeds — 1,624
chunks, 1,624 vectors, one ontology family, 10 files — the 10 layer files are
byte-identical to the repo, and the new index gives the same top-5 search and
the same `align` response. The model service was never reached.

The plant: change one chunk's `embed_hash` in a copy of the repo; the checker
exits 1 with `chunks with no embedding: 1`. The 0-call test fails if the
install calls the embedder.

Not proven: the clean-room is on the same machine. A second physical machine
is still owed.

## 2. A quotation is checked

The bench asks the live `/oicp/v1/align` about labelled quotes and
`/oicp/v1/verify` about claims:

```sh
python3 scripts/quote_bench.py \
  --bank quality/quotes/bank.json \
  --endpoint http://127.0.0.1:9843 \
  --out quality/quotes/runs/2026-10-29/align.json
```

On the capstone with the 27B judge
(`quality/quotes/runs/2026-10-29/align.json`):

| | |
|---|---|
| align cases | 13: 4 verbatim, 4 differ, 5 nowhere, 0 could-not-judge |
| verbatim recall | 1.0000 |
| fabricated quotes not verbatim | 1.0000 |
| wrong-source misses | 0 |
| ellipsis reported elided | 1.0000 |
| verify cases | 14: false-pass 0, false-fail 5, could-not-judge 0 |

The red lines: a verbatim quote is verbatim; a fabricated quote is not; a
quote attributed to the wrong essay does not align to it; an ellipsis is
reported as an elision. The bench exits 1 when a red line fails and 3 when
the align endpoint cannot judge.

The verify result is a finding. The judge supports the two body-stated claims
(`published in 1788`, `addressed to the people of New York`) and marks five
header/author/date claims unsupported (`Federalist No. 51`'s date, No. 10's
Madison, No. 1's Hamilton, the 85 essays, the first publication dates). The
seven fabricated claims all stay unsupported. The checker's sentence search
is reading the bodies, not the headers; that is the next fix, not a label
change.

The bank is `quality/quotes/bank.json` (the Federalist capstone). The four
paraphrases are hand-written by the agent; the operator's review is owed.
They are reported, not scored: two align with substitutions and two read
nowhere.

## 3. The ontology's worth

The SEP bank, same retrieval, writer, judge and budget, with and without the
family's `[Atlas highlights]` (`judge-full.json` vs
`judge-chunks-only.json`):

| | atlas | chunks-only | closed-book |
|---|---|---|---|
| strict | 0.7671 | 0.7960 | **0.8357** |
| chunk | 0.9692 | 0.9692 | n/a (no retrieval) |
| source | 0.8444 | 0.8444 | n/a |
| judge | 0.9312 | 0.9193 | **0.9388** |
| judged yes / no | 148 / 11 | 146 / 13 | 150 / 9 |
| budget hits | 6 / 21 | 8 / 21 | 0 / 21 |

The atlas-vs-chunks-only run does not show a clear gain, and the paired 95%
bootstrap intervals include zero: strict +0.0289 [−0.0111, +0.0757], judge
−0.0119 [−0.0374, +0.0136]. The chunks-only arm hit the reasoning budget
twice as often, a confound.

The **closed-book arm** is the pre-training floor, and it is higher than both
grounded arms: strict **0.8357** (vs 0.7671 atlas; +0.0686, 95% CI [+0.0137,
+0.1283], which excludes zero) and judge **0.9388** (vs 0.9312; the interval
includes zero). The 35B answers this canonical bank from memory at least as
well as it does with the corpus. The bank is **pre-training-saturated**;
retrieval and ontology cannot show a gain on it. That is a fact about this
bank and this model, not about ontology.

The **4B writer** (the weaker-pre-training control, same bank and judge):

| | closed-book | chunks-only | atlas |
|---|---|---|---|
| strict | 0.6938 | 0.7402 | 0.7453 |
| judge | 0.8761 | 0.9076 | 0.8959 |
| judged yes / no | 140 / 19 | 142 / 15 | 139 / 16 |
| could-not-judge | 0 | 2 | 4 |
| budget hits | 3 / 21 | 6 / 21 | 2 / 21 |

The retrieval helps the 4B (chunks − closed: judge +0.0315, strict +0.0464;
both intervals include zero). The atlas's marginal over chunks is +0.0051
strict and −0.0117 judge (intervals include zero): the highlights still do
not show a gain. The weaker writer makes the retrieval's value visible, not
the ontology's.

The **obscure bank** (`summarize_obscure.toml`, six specialist summaries,
60 facts) makes the pre-training confound starker:

| | closed-book | chunks-only | atlas |
|---|---|---|---|
| strict | 0.8000 | 0.6500 | 0.6333 |
| judge | 0.9000 | 0.7333 | 0.7667 |
| judged yes / no | 54 / 6 | 44 / 16 | 46 / 14 |

The closed-book arm is significantly better than both grounded arms
(closed − chunks: judge +0.1667, CI [+0.0500, +0.2667]; closed − atlas:
judge +0.1333, CI [+0.0667, +0.1833]). The retrieved chunks carry only
0.7667 of the facts, and the grounded prompt tells the model to use only
the passages, so it overrides knowledge it has. The atlas's marginal over
chunks is not significant (judge +0.0333, CI includes zero). The "obscure"
bank is not obscure to this 35B: its facts are canonical (Gentzen, cut
elimination, Frege's theorem), even though the articles are specialist.

The **hybrid prompt** (passages where they help, own knowledge otherwise)
on the same bank:

| | closed-book | chunks-only | atlas |
|---|---|---|---|
| strict | 0.8000 | 0.6833 | 0.6833 |
| judge | 0.9000 | 0.8481 | 0.8333 |
| judged yes / no | 54 / 6 | 50 / 9 | 50 / 10 |

The hybrid prompt recovers much of the gap: chunks +0.1148 judge over the
"use only" chunks (CI [+0.0333, +0.2111]), atlas +0.0667 over the "use
only" atlas (CI [+0.0333, +0.1000]). The prompt restriction was a large
part of the retrieval's harm. The closed-book is still significantly
better than the hybrid grounded arms (chunks −0.0519, CI [−0.0852,
−0.0167]; atlas −0.0667, CI [−0.1000, −0.0333]); the chunks' 0.7667 fact
coverage is the limit. The atlas's marginal over chunks is not positive
(−0.0148, CI includes zero).

This is one cell, not "no ontology". It is this field atlas (447,329 records,
33.1% placed), this 21-question canonical bank, these two writers, this 27B
fact judge, and one highlight-only use: the family's placed quotes on the
chunks that hybrid retrieval already returned. The ontology's graph and
retrieval role (the `ground` walk) is not in the arm, and citation/quote
support is not measured.

The controls now: a **truly obscure bank** whose facts are not canonical
(the 35B's closed-book is still 0.90 here); an **ontology-grounded
retrieval** arm (the graph selects evidence, not just re-quotes the
retrieved chunks); a **random-highlights** control; and the **4B on the
obscure bank**.

## 4. Absence, and the claim judge

The DR on a question the corpus cannot answer (`What do the Federalist Papers
say about quantum computing?`, `--search-source corpus`, the capstone):

| | |
|---|---|
| report | names the absence: "absolutely no mention ... quantum computing" |
| the absence claim | `could-not-judge` (a universal negative) |
| claims | 459: 7 passed, 262 failed, 190 could-not-judge |
| judge | the configured primary (the 35B); the plan's judge is the 27B |

The report names the absence, and the judge does not pass a quantum claim.
The 7 passed claims are not human-checked, so the claim-level false-pass is
not measured; the writer overreaches (262 failed) and the primary judge is
strict. A poisoned-source drill and a 27B judge slot are the next steps.
The records are `quality/claims/runs/2026-10-29/absence/`.

## Remaining

- The truly-obscure-bank, ontology-grounded retrieval, random-highlights
  and 4B-obscure arms; the closed-book, hybrid and 4B arms show the bank,
  the prompt and the chunks' coverage are the limits.
- A second physical machine for the layer round-trip.
- The poisoned-source drill (the claim-level false-pass); the absence half is
  measured above.
- The 27B judge slot for the DR: the configured primary (the 35B) judged the
  absence run, not the plan's 27B.
- The verify checker's header reading, exposed by the 5 false-fails.
- The operator's review of the hand-written paraphrase labels.

## Reproduce

The records above are the capstone demo (`demo/capstone`) and the SEP estate
(`/tmp/sep-hf-data`); the commands are generic. Point `layers_check.py` at
any index or published repo, and the quote bench at a bank drawn from your
own texts. The quote bench needs a judge for the verify half; without one it
reports `could_not_judge` and says why rather than inventing a verdict.
