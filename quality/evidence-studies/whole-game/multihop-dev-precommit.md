# Dev multi-hop: what each result would mean, written before N is scored

Written 2026-11-17, after D run 1 was scored (28/37 verified, 30/37 correct) and
before any N row on these questions was scored; N-mh-r1 had 7 rows, unread for score.

The 37 questions are `pilot2-dev/multihop-dev.jsonl` (dissent-from 13,
co-dissenters 12, dissented-authors 12), scored by `scorer.py --variant base`,
unchanged. Graph 2fd533da (p4data) for every arm.

The arms:
- D: the whole table in one prompt, run once on binary 5799efcc24a6.
- N: the engine tools, run once on the same binary, where a `where` stops at depth 2.
- N4: N on 0d9cbfe2 (binary 9812d434de73), where a `where` nests to 4. Run twice.

What each outcome means:

1. **Is the grammar necessary at 60 cases?** D's verified count is 28, from one
   run. N4 has two runs.
   - Both N4 runs at or below 28: not necessary, on accuracy.
   - Both N4 runs above 28: necessary, by the smaller of the two margins, stated as
     a number.
   - One above and one below: the experiment cannot tell, and needs more runs. It
     is not evidence either way.
2. **What does the depth change buy?** It is measurable only if both N4 runs exceed
   N's single run by more than the gap between the two N4 runs; then it is stated
   as that number. Otherwise it is not a measured effect.
3. **Does depth 4 work in practice?** Count N4's calls per question and its
   share of questions answered in one nested query. If the model rarely writes
   the nested form, the engine change is right and the grammar's text does not
   teach it. That is a separate fix, to the documentation, not to the executor.
4. **A tie on accuracy (the likeliest reading) is a cost result, not a null.** If
   accuracy ties, the cost trade decides the recommendation. D is token-cheap and
   2.5-3x slower; N4 is fast and heavy on prompt tokens. The recommendation is
   then N4 for anything that must answer quickly and D for bulk offline work, and
   the grammar's case is latency plus the claim threshold near ~4,000 claims. That
   is the operator's economic claim (precompute once, pay less per question)
   measured.
5. **Is the scorer deciding the comparison?** Each arm's correct-but-unverified
   count is reported beside its verified rate, as a measurement limit of a scorer
   built against the harness's answer shape (D: 2 of 37, 0388 anchor and 0390 id
   format).

## What each run is (oc-x94dkx, before N4 ran)

- **N-mh-r1 is "N before the depth fix"**, a baseline and not an arm score. It is
  reported only to show what the missing depth cost: a finding about the query
  layer. Its 15 calls on 0388 are the pre-fix cost.
- **N4-mh-r1 and N4-mh-r2 are the two runs of the fixed arm.** Their spread is the
  one that matters, and the comparison with D is D r1 against N4, since D had no
  depth limit. Cost is reported pre-fix (N) and post-fix (N4) separately.
- **The fix was tuned on these questions.** The depth limit was found from these 37
  dev questions' traces and fixed before the N4 runs, so N4's score on them is an
  upper bound for a fresh corpus. On a sealed draw, the grammar text is fixed
  before the draw. The finding holds only if the limit is as general as it looks:
  two records joined through a statement is structural, not court-specific.
- **The engine finding stands on its own.** The four-level query for 0388 returns the
  key's 7 justices with their votes cited, in 0.24 s and one call, where N before
  the fix needed 15 calls. It is recorded beside the D result, not under it.

## Results (2026-11-18), read against the rules above

Scored by `scorer.py --variant base`, unchanged, on all 37 questions for every run. Graph 2fd533da.

| run | verified | correct | correct, unverified | calls per question: 1 / 2-3 / 4-10 / 10+ | s per question | prompt + completion tokens per question |
|---|---|---|---|---|---|---|
| D r1 | 28 | 30 | 2 (0388 anchor, 0390 id format) | none (no tools) | 617 | 153k once, then 0.2k + 4.6k |
| N r1, before the fix (baseline) | 30 | 30 | 0 | 0 / 0 / 25 / 12 | 280 | 70k + 3.0k |
| N4 r1 | 31 | 31 | 0 | 0 / 3 / 24 / 10 | 266 | 70k + 2.8k |
| N4 r2 | 30 | 30 | 0 | 0 / 6 / 22 / 8 (one row made no call) | 268 | 63k + 2.7k |

**The result: verified margin 2, and both are the scorer's shape rules against D's
delivery; on content the arms tie at 30-31.** So the cost trade decides (outcome
4): N4 for latency, D for batch. The grammar's remaining case is the ~4,000-claim
threshold.

**The ceiling, a separate finding: on all five questions every arm misses, the graph
follows the paper and the key follows SCDB's coding.** Five questions get the
identical wrong answer from four runs across two deliveries and two binaries. So
no arm can verify more than 32/37 against this key. Recomputed from the graph's
votes (`ontology table --json`), counting "concurrence in part and dissent in part"
as a dissent reproduces the key exactly on 0389, 0436, 0443 and 0444. The key
reads SCDB's `majority` code, where 1 means in the minority, and that includes
part dissents. The fifth, 0427, is the other way round. The graph records Harlan
dissenting in Cardona v. Power because the U.S. Reports page says "[For dissenting
opinion of Mr. Justice Harlan, see ...]" (claim-0142). SCDB codes that vote 4, a
special concurrence, with `majority` 2 (caseId 1965-127). One vocabulary decision
(do part dissents count as dissents?) prices 4 of the 37 dev multi-hop questions,
and one SCDB coding prices the fifth. The graph's readings quote the papers in
every case.

**Across the corpus** (court-graph FINDINGS §40, `key_against_graph.py`): of 536 SCDB
justice votes the graph states a stance on 245, agrees with the key on 235, and on the
other 10 follows the paper where the key does not.
It is the first measurement in the campaign where the instrument was wrong and the
system right, and it covers the 245 votes the graph reads, not the 291 it does not.

**Pilot 1.** Its questions were keyed by the same code (`families.py`, SCDB
`majority` 1 = dissent), so the same convention applies there. Both arms were
scored against it, so the paired comparison holds, and the absolute rates are lower
bounds. Pilot 1's committed record is not reopened. The twin's questions were not
inspected for this.

How each rule reads:

1. **Is the grammar necessary at 60 cases?** By rule 1 as written: N4 31 and 30 are
   both above 28, so it is necessary on accuracy, by 2. By outcome 5, those 2 are
   exactly D's correct-but-unverified rows: a cited span without the anchor
   (0388), and zero-stripped ids (0390). So the margin is the scorer's shape rules
   against D's delivery, not a difference in answers. Both statements are true,
   and the second is the one to quote.
2. **What did the depth fix buy?** Not a measured effect on accuracy: N4's runs are
   31 and 30 against N's 30, and the N4 gap is 1. It did buy calls and time: 9.6
   to 7.8 and 7.6 calls per question, 280 to 266 and 268 s.
3. **Does depth 4 work in practice?** Partly. The model wrote a query of depth 3 or
   more in 25 and 22 of 37 questions, and 24 and 19 of those matched; before the
   fix all 16 attempts were refused. But it finished in two or three calls on
   only 3 and 6 questions, and in one call on none. It writes the nested query,
   then keeps checking. By the rule, that is a documentation and harness
   question, not an executor one.
4. **The cost trade.** N4 is 2.3x faster per question at every question count:
   D's wall clock is 1,657 s once plus 617 s a question, N4's 267 s a question.
   D is cheaper in tokens from about the third question on: 153k once plus 4.8k a
   question, against N4's ~69k a question. So the recommendation is the
   pre-committed one: N4 for anything that must answer quickly, D for bulk
   offline work. The grammar's further case is the claim threshold, near ~4,000
   claims, past which the table no longer fits. N4's score is an upper bound for a
   fresh corpus (the fix was found on these questions); on these numbers that
   does not change the reading.
5. **Is the scorer deciding?** For D, yes, by 2 rows. For N and N4, no: 0 rows each.
