# Fiber bars — results, 2026-12-15

Bars: BARS.md (dac4df73, committed before any run). Instrument: `src/main.rs`
(`fiber <map.json> <notebook>...`), run in the toolbox over the map door's
`/map.json` on the live copy and runs/hl1.memory.jsonl, lc3.memory.jsonl,
lc6.evidence.jsonl.

## 1. Reach — passed, and the bar does not say what it was meant to

21 of 21 matters have at least 30% of their cited documents beyond their
main conversation and its span (44% to 92%; the ECN matter 162 of 183, the
TLS-handshake matter 156 of 182). The bar asked for half.

The pass is uninformative. A main conversation spans 0 to 62 days of a
ten-year record, so almost any document lies outside it; a random set of
documents of the same size would also pass. The bar named two degenerate
passes (a sprawling subject, tiny matters) and missed this one: scatter is
not fiber. What 1 shows is only that questions about a history cite across
years and threads, which they must. Whether those citations are *connected*
(found by following one to the next) rather than separately searchable is
what bar 4's placebo and a search-only control decide.

## 2. Convergence — failed

Each of the 16 independent questions (quic-q*, at least 4 cited documents)
opened its own matter: first 8 opened 8, last 8 opened 8. No independent
question met the rule with any earlier one, and no chain question met a
holdout question. Within chains, 6 of 12 joined an earlier question of their
chain (q2, q3, q5, q6, q9, q12); q8 and q11 opened their own though written
in the same chain.

What it means here: on this notebook, use grew where one line of inquiry
kept going and nowhere else. The holdout questions were written to stand
apart, so this material could only pass if independent askers kept landing
on the same documents; they did not. Whether real use converges needs real
use.

## 3. Staleness shows — passed

Mail 0499a598e6da4fed (Lars Eggert, 5 Feb 2018, "Re: Doodle poll for Feb
2018 remote interop day"), cited once, by one note of quic-q15, in one
matter. One word of its own text changed in the live source
(2018-02.mail line 21966, "final choice" to "final date"); `update`: 0 new,
1 changed, 0 gone, 40 s. `/map.json`: "Remote interop days" not_found 0 to
1, every other matter 0 to 0, quic-mail 12,221 documents before and after,
the old key gone. Restoring the line and updating again returned the record
to snapshot af8fc897 and every not_found to 0.

Gap: the page says the document is "no longer in the records" when it was
edited, not removed. A note holds the document's key (its text's hash) and
not its source id, so it cannot tell an edit from a deletion.

## 4. Help — not run

BARS.md gates 4 on 1 passing. 1 passed as written, but its pass carries no
evidence for 4, and 4 is where the claim stands or falls: a cold run, the
matter, and a size-matched placebo matter, against repeat-run noise.
