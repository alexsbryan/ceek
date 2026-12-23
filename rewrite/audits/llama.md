# Audit of the llama candidate repair

Row `REVIEW-audit-llama`. This audit checks the `llama-candidate` repair
(`d44cea832fa3`) against B1, defect 4 and defect 5 of
[`records.md`](records.md). It logs every candidate command and checks that
each result marked `computed_by: "candidate"` comes from a command naming its
subject. It reruns the records audit's Appendix A caller and `/bin/false`
plant, reruns the row test, plants negative controls in disposable copies and
drives the scenario CLI on complete and incomplete fixtures. **This audit
gives no case credit.** No model, judge, network, private corpus or
registered input was used. Only this file was changed.

**Verdict: passed at `41c775a` (re-audit). B2 is labelled and routed.** The
first pass failed at `6346237` and routed B2 to the director. The director's
decision (`41c775a`) labelled the 17 queries' candidates
`computed_by: "evaluator"` and routed the missing capability to rows
`claims-read`, `claims-query`, `llama-queries` and
`REVIEW-audit-llama-queries`. See "Re-audit at `41c775a`". This closes the
row, not the 17 queries: until `llama-queries` lands, their candidates count
as "could not judge" for the product.

| Records defect | Status at `41c775a` |
| --- | --- |
| B1, the five shapes | **Closed.** Unchanged since `6346237`. All four shape controls fail as before. |
| B1, the 17 queries' candidate rows | **Labelled and routed (B2).** The rows are still the evaluator's reading, and now say so: `computed_by: "evaluator"` in `measure`, the scenario CLI and the trials summary. They count as could not judge. Repair: `claims-read`, `claims-query`, `llama-queries`; audit: `REVIEW-audit-llama-queries`. |
| 4, self-declared sealed claim | **Closed for population and total.** Unchanged. `exact` is still self-declared (defect 3). |
| 5, lost refusal reason | **Closed.** Unchanged. |

The first pass's table follows, kept as it was recorded.

| Records defect | Status at `6346237` |
| --- | --- |
| B1, the five shapes | **Closed.** Each shape is answered by `select` and `open-document` on a prepared graph root. Each subject appears as a `select --field KEY=SUBJECT` argument. A candidate that answers `kind=fixes` selections wrongly changes four of the five shapes. The `/bin/false` plant now fails. |
| B1, the 17 queries' candidate rows | **Not closed (B2).** The candidate stores the evaluator's reading and filters it. `extract_records` (Python) still reads the findings recipe. The candidate's recipe for those records has no rules. Every row's attributes and citations are `extract_records` output. Ordered comparisons and negation run in Python. The result is still labelled `computed_by: "candidate"`. |
| 4, self-declared sealed claim | **Closed for population and total.** Appendix C's 1000/1000 over 2 questions and 3 documents is now refused. `exact` is still copied from the manifest, and nothing relates key IDs to question IDs (defect 3). |
| 5, lost refusal reason | **Closed.** `trials.run` now reports `change 6127 is absent from discussions`. Reverting the repair makes the row test fail. |

## Re-audit at `41c775a`

The re-audit ran from the repository root at
`41c775a1fe2b261f9361c1a3f57e0c228c599d02` (tree
`332b30dbe54e3b695da0a14b0aa76bb90e16e7b8`) with a clean working tree. Since
`6346237` only the director's commit changed the audited files:
`quality/rewrite/llama.py` (+8/−4: the label at `llama.py:1793`, a comment
above it and the docstring at `llama.py:25-33`) and
`quality/rewrite/test_llama.py` (+2/−2: `:320` and `:393` now expect
`evaluator`). `git diff --stat 6346237 HEAD -- rewrite/crates
quality/rewrite/trials.py` is empty. The scripts under
`/tmp/llama-audit/scripts/` were checked byte for byte against Appendices
A–E. Appendices A–D were rerun. Appendix E was not, because `41c775a`
applied its correction. Line numbers in the sections below "Re-audit" are
at `6346237`. At `41c775a`, `extract_records(docs, recipe)` is
`llama.py:1749` and the empty recipe is `llama.py:1450`.

| File | SHA-256 at `41c775a` |
| --- | --- |
| `quality/rewrite/llama.py` | `116ed58daaf93f3c1fe9719df1864f746faa8beab63230ad76927a98d7b59667` |
| `quality/rewrite/test_llama.py` | `bbb41c85dbfe4cc105e793ec2a82b24662c094a14eac634f42ae8f5409c4d91d` |
| `quality/rewrite/trials.py` | `765b4b41f0d8da90bb38d3a2c11df6da11054480ea82df8384431b36f42f73bf` (unchanged) |
| `rewrite/target/debug/ceek` (rebuilt by `cargo xtask rewrite`) | `885bc1e08c9add597c5cec985b01508231f198bc52df3800e398f985097aeaae` (unchanged) |
| `/tmp/llama-audit/scripts/b1_caller.py` | `331935ad7edc3a296cb667f13fbbdbbbac6f376f37f9e34336124458407991c1` (unchanged) |
| `/tmp/llama-audit/scripts/b2_caller.py` (Appendix D) | `54d6e5b4e7083d633e7679410fda31310eef1173b5271315d0b025ebbb189a88` |
| `/tmp/llama-reaudit/scripts/label_plant.py` (Appendix F) | written for this re-audit |

| Command | Result at `41c775a` |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 203 Rust tests passed, 0 failed, 2 ignored. |
| `python3 -m unittest discover -s quality/rewrite -p test_llama.py` (row test) | `Ran 10 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite` | `Ran 160 tests … OK` |
| `python3 -I /tmp/llama-audit/scripts/b1_caller.py -v` (records Appendix A) | `Ran 1 test … OK` |
| `python3 -I /tmp/llama-audit/scripts/b2_caller.py -v` (Appendix D) | `Ran 1 test … OK`. At `6346237` it failed. It passes now under the label, not because the count stopped moving (Appendix F, step 1). |
| `python3 -I /tmp/llama-audit/scripts/boundary.py` (Appendix A) | Unchanged except the label: 86 candidate calls (`align` 19, `ask` 4, `build` 4, `groups` 4, `map` 2, `open-document` 23, `read` 4, `select` 26). Shapes all `candidate`, each with one `select --field KEY=SUBJECT` on `discussions-graph-root`. `candidates` is `{"computed_by": "evaluator", "count": 2}`. The query root's recipe still has 0 rules. `extract_records` read 17 records, with 13 `lt` and 3 `eq` comparisons in Python. The rows still equal `evaluate_query`'s. `known_keys` short-circuits: 0. |
| `python3 -I /tmp/llama-audit/scripts/plant.py /tmp/llama-reaudit/plants` (Appendix B) | All 12 lines match the first pass. Control: 10 OK. `/bin/false` on the shape test: errors=1. `kind=fixes` empty: failures=4. `align` empty: `0 != 1`. Both relabel plants: 10 OK (defect 2). Reading drops `code_default`: `0 != 1`. `_compare` inverted: `0 != 1`. `LIMIT = 1`: failures=3, errors=2 (defect 4). Defect 5 reverted: caught. Both defect 4 checks removed: caught. |
| `python3 -I /tmp/llama-audit/scripts/repro.py /tmp/llama-reaudit/run1` (Appendix C) | Same exits, stderr and candidate call counts as the first pass (86, 86, 8, 7, 77, 74). The only change is `candidates`: `["evaluator", 2]` in the complete, fix-edges-removed and unknown-subjects runs. Defect 4 and 5 results are the same. |
| `python3 -I /tmp/llama-reaudit/scripts/label_plant.py /tmp/llama-reaudit/label` (Appendix F) | At `HEAD`: before `{"computed_by": "evaluator", "count": 2}` and after a Python-only reading change `{"computed_by": "evaluator", "count": 0}`. With the label reverted to `candidate` in a copy: B2 caller `FAILED (failures=1)` (`default-via-member` 1 ≠ 0), and row test `FAILED (failures=2)` (`'candidate' != 'evaluator'` in the shape test and the count test). |

What the re-audit shows:

- **The 17 queries say `computed_by: "evaluator"`** at all three places a
  reader sees them: `measure()["manual"]["candidates"]` (`llama.py:1793`,
  copied at `:2600`), the scenario CLI output (Appendix C) and the trials
  summary (`_summary_from_result`, `llama.py:2734`). The docstring says why
  (`llama.py:25-33`).
- **They count as could not judge for the product.** Python's reading still
  decides the count: dropping `code_default` from `extract_records` moves it
  from 2 to 0 with the same binary. So no candidate credit is possible, and
  the label is accurate. Neither `llama.py` nor `trials.py` turns a label
  into a verdict. `grep -n -i "could not judge\|verdict"` finds nothing in
  either file. Could not judge is therefore the reading this audit and the
  director's decision record. A receipt reader must apply it to `evaluator`
  (defect 8).
- **The B2 check is still live.** The Appendix D caller passes only because
  the label is `evaluator`. Reverting the label in a disposable copy makes
  both the B2 caller and the row test fail (Appendix F), so a relabel back to
  `candidate` without the repair is caught twice.
- **B1 (shapes), defect 4 and defect 5 still hold.** Every control from the
  first pass gives the same result.
- **B2 is labelled and routed.** The capability (typed claim records by
  recipe rule, and a public typed query command) is ordered as `claims-read`
  then `claims-query`. The 17 queries through it, together with defects 2
  and 4, go to `llama-queries`. `REVIEW-audit-llama-queries` will rerun
  Appendix D and both relabel plants against the repair. `sep`, `mail`,
  `clients` and `research` wait on that audit
  (`ralph/next/ceek-breadth/STATE.md:99-109`).

## B2 in one paragraph

`_candidate_queries` (`llama.py:1744`) calls `extract_records(docs, recipe)`
(`llama.py:1747`). That is the Python version of the old engine's enrichment
that B1 named. It writes each record's attributes and citations into document
metadata (`attributes_json` and `provenance_json`, `llama.py:1755-1756`). It
then builds a candidate root whose recipe has `"rules": []`
(`llama.py:1448`). The candidate reads nothing. It returns exact-match
memberships (`select`), distinct values (`groups`), key pairs (`align`) and
the stored metadata (`open-document`). Python applies the `lt` comparisons on
those values (`llama.py:1547-1549`, 13 calls on the fixture). It also applies
negation as set difference (`llama.py:1553`) and target-valued comparisons
(`llama.py:1615`). The module docstring says "the query predicates and rows
are the candidate's" (`llama.py:25-30`), and the result says
`computed_by: "candidate"` (`llama.py:1789`). Two plants show who decides the
count. Drop one record type from the Python reading, or invert the Python
comparison, and the count labelled `candidate` changes while the binary stays
the same. Under rule 4 and the row's own text ("never count an evaluator
result as the candidate's"), this is a relabelled substitution.

The candidate lacks the capability. A candidate recipe rule is
`{field, pattern, subject}` (`rewrite/crates/ceek-corpus/src/recipe.rs:31`).
A typed query is `{field, subject?, value?}` with exact matching
(`rewrite/crates/corpus-protocol/src/lib.rs:49`). `select` and `groups` take
exact `KEY=VALUE` conjunctions and a literal `--contains`
(`rewrite/crates/ceek/src/main.rs:94-127`). The findings recipe needs more:

1. **Recipe reading:** multi-attribute claim records, `documents` kind and
   extension filters, entity records from metadata sources, `each`/`split`/
   `item` expansion, quantity typing and longer-span suppression.
2. **Typed queries:** ordered quantity comparison (`lt`), negated filters and
   relations, target-valued filters and nested relations.

## Revision and inputs (first pass, `6346237`)

The audit ran from the repository root at
`6346237823d30a20fa041052fd075671d4ce5f1e` (tree
`68acfce5e1a253a7bf2bf8f6b1b3fa373997def6`) with a clean working tree. The
repair landed at `d44cea832fa3`. It changed only `quality/rewrite/llama.py`
(+867/−44) and `quality/rewrite/test_llama.py` (+105/−10). `git diff --stat
1a03cdb HEAD -- rewrite/crates` is empty, so no product code changed.

| File | SHA-256 |
| --- | --- |
| `quality/rewrite/llama.py` | `fb8bfcb0f00183d362fd6328c3601ab4eaba6d00839bb31ae86ede98ba47ec2f` |
| `quality/rewrite/test_llama.py` | `ae583caf9053cdcdc96a8d984ff4284d7cb50bc9bfc882b3f7677aa17c702a46` |
| `quality/rewrite/trials.py` | `765b4b41f0d8da90bb38d3a2c11df6da11054480ea82df8384431b36f42f73bf` (unchanged since the records audit) |
| `rewrite/target/debug/ceek` (built by `cargo xtask rewrite`) | `885bc1e08c9add597c5cec985b01508231f198bc52df3800e398f985097aeaae` (the same digest the records audit recorded) |
| `/tmp/llama-audit/scripts/b1_caller.py` (records Appendix A, extracted verbatim from `records.md`) | `331935ad7edc3a296cb667f13fbbdbbbac6f376f37f9e34336124458407991c1` |

The scripts in the appendices were saved under `/tmp/llama-audit/scripts/`
and run from the repository root with `python3 -I`. Every input comes from
`test_llama.py`'s own writers (`LlamaFixture`, `_discussions`,
`_manual_records`) and the tracked `tutorial/llama` recipe and queries.

## Commands run and what they showed (first pass, `6346237`)

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 203 Rust tests passed, 0 failed, 2 ignored (the named live-model tests). |
| `python3 -m unittest discover -s quality/rewrite -p test_llama.py` | `Ran 10 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite` | `Ran 160 tests … OK` |
| `python3 -I /tmp/llama-audit/scripts/b1_caller.py -v` (records Appendix A) | `Ran 1 test … OK`. All five shapes and `candidates` now say `candidate`, so the caller's argv check applies to every shape and passes. |
| `python3 -I /tmp/llama-audit/scripts/boundary.py` (Appendix A) | 86 candidate calls: `align` 19, `ask` 4, `build` 4, `groups` 4, `map` 2, `open-document` 23, `read` 4, `select` 26. See "Who computes what". |
| `python3 -I /tmp/llama-audit/scripts/plant.py /tmp/llama-audit/plants` (Appendix B) | 12 runs: one unplanted control (passed), 11 plants. 9 made their test fail. The 2 relabel plants passed (defect 2). |
| `python3 -I /tmp/llama-audit/scripts/repro.py /tmp/llama-audit/run1` (Appendix C, the integrated reproducer) | 6 scenario CLI runs, one `trials.run` refusal and 5 sealed manifests. See "Complete against incomplete evidence". |
| `python3 -I /tmp/llama-audit/scripts/b2_caller.py -v` (Appendix D) | `FAILED (failures=1)`: `default-via-member` goes from 1 to 0 when only the Python reading changes. The binary is the same and the label still says `candidate`. |
| `python3 -I /tmp/llama-audit/scripts/b2_fix.py /tmp/llama-audit/b2fix` (Appendix E) | In the corrected copy: row test `Ran 10 tests … OK`, B2 caller `OK`, records Appendix A caller `OK`. |

## Who computes what

Output of Appendix A on the row test's fixture:

| Result | Label | What the candidate did | What Python did |
| --- | --- | --- | --- |
| `one_hop` (issue 101) → 1 | `candidate` | `select --field issue_number=101 --field kind=fixes`, then `select` of the change and `open-document` | Wrote one document per issue, change, `fixes`, `touches` and `reported` edge from GitHub's fields (`llama.py:2080`). Chained the selections and set `Stated`/`NotSearched`. |
| `empty` (issue 102) → 0, `NotSearched` | `candidate` | `select --field issue_number=102 --field kind=fixes` (total 0) | same |
| `by_a_file` (`src/b.c`) → 1 | `candidate` | `select --field file=src/b.c --field kind=touches`, then `fixes` and `issue` selections | same |
| `files_of_an_issue` (issue 101) → 2 | `candidate` | `select --field issue_number=101 --field kind=fixes`, then `touches` selections | same |
| `openers` (`alice`) → 1 | `candidate` | `select --field author=alice --field kind=reported`, then `fixes` and `change` selections | same |
| `candidates` → 2 (`default-via-member` 1, `option-default-via-member` 1) | `candidate` | `build` with a recipe of **0 rules** (field `record.placeholder`), then `select`, `groups`, `align` and `open-document` over 17 stored records | **`extract_records` read all 17 records.** It made 13 `lt` and 3 `eq` comparisons, plus every negation. The rows equal `evaluate_query`'s exactly, and each row's attributes and citations are `extract_records` output. |

Every shape subject appears in a `select` on `discussions-graph-root` as an
exact `--field KEY=SUBJECT` argument. That is stricter than the row test's
substring check (`test_llama.py:388-392`). The `known_keys` short-circuit
(`llama.py:1310`, `:1329`) answers without a candidate call. It fired 0 times
on this fixture (defect 5).

## Complete against incomplete evidence

Each run used `python3 quality/rewrite/llama.py measure` with explicit input
paths through a wrapper that logs every candidate argv. Exit 2 is a named
refusal on stderr.

| Variant | Exit | Candidate calls | What the scenario reported |
| --- | --- | --- | --- |
| complete fixture | 0 | 86 | `repeat_penalty` 1.1 / `penalty_repeat` / 1.00, conflict true. 17 queries, candidates `candidate` 2, audited mismatches `absent`. Shapes all `candidate`: `one_hop` Stated 1, `empty` NotSearched 0, `by_a_file` Stated 1, `files_of_an_issue` Stated 2, `openers` Stated 1. 0 quote fields. Full history `absent`. |
| records Appendix C sealed manifest: 1000/1000 over 2 questions and 3 documents | 2 | 86 | `llama: sealed audit population mismatch: expected 72134, got 3`. The manifest is checked only after all candidate work (defect 7). |
| change 6127 removed | 2 | 8 | `llama: change 6127 is absent from discussions` |
| `server.cpp` removed | 2 | 7 | `llama: repeat_penalty has no server read` |
| every `closingIssuesReferences` emptied | 0 | 77 | All five shapes `NotSearched` 0. This matches the reject line: an empty result with no reader is not searched. |
| every shape subject absent (issue 999, `absent.c`, `nobody`) | 0 | 74 | All five `NotSearched` 0. No subject is named as absent from the inputs (defect 6). |
| `trials.run` with change 6127 removed (defect 5) | — | — | `TrialError: change 6127 is absent from discussions` |

`full_history_claim` on synthetic manifests (defect 4):

| Manifest | Result |
| --- | --- |
| 3 documents, 2 of 2 | refused: `population mismatch: expected 72134, got 3` |
| 72,134 documents, 1000/1000 over 2 questions | refused: `total 1000 does not match 2 questions` |
| 72,134 documents, 2 of 2 | `sealed`, exact 2, total 2 |
| the same files, exact 0 of 2 | `sealed`, exact 0, total 2. `exact` is the manifest's own statement. |
| key IDs `x`,`y` against questions `q1`,`q2`, 2 of 2 | `sealed`, exact 2, total 2. Only the record counts are related. |

## Expected answers stay out of the product

- The repair touched no product code (`git diff --stat 1a03cdb HEAD --
  rewrite/crates` is empty).
- `grep -rnIil -E "repeat_penalty|penalty_repeat|6127|llama|72,?134|d0a6dfeb"`
  over `rewrite/crates/*/src/*.rs` returned nothing.
- The candidate argv log holds no expected count. The mismatch and sealed
  audits are read only in Python (`load_mismatch_audit`,
  `full_history_claim`). `FULL_HISTORY_POPULATION = 72134` is the registered
  population from `case.llama`'s reject line. It is a check, not an answer
  passed to the binary.

## Negative controls

Each plant extracted `quality/rewrite` and `tutorial/llama` at `HEAD` into
its own directory and applied exact replacements. It ran the named test there
with `CEEK_LLAMA_BINARY` set to the lane binary, `/bin/false` or a wrapper
that answers one kind of command wrongly (Appendix B).

| Plant | Test | Reading |
| --- | --- | --- |
| none (control) | all 10 OK | The copy reproduces. |
| records Appendix D: `CEEK_LLAMA_BINARY=/bin/false` for the shape test | FAILED (errors=1): `candidate command exited with code 1` | **The B1 check now fails, as the records audit required.** |
| candidate answers every `kind=fixes` `select` with no IDs | shape test FAILED (failures=4): `one_hop`, `by_a_file`, `files_of_an_issue`, `openers` | The shapes depend on the candidate's answers. |
| candidate answers every `align` with no candidates | count test FAILED: `0 != 1` | The query count depends on the candidate's alignment. |
| shapes replaced by `query_shape` output relabelled `candidate`, candidate commands still run | **all 10 OK** | The row test cannot tell candidate rows from evaluator rows (defect 2). |
| query rows replaced by `evaluate_query` output, label unchanged | **all 10 OK** | the same (defect 2) |
| Python reading drops `code_default` records | count test FAILED: `0 != 1` | **Python's reading decides the count labelled `candidate`** (B2). |
| Python `_compare` inverted in `_filter_ids` | count test FAILED: `0 != 1` | **Python's comparison decides it too** (B2). |
| `_CandidateRoot.LIMIT = 1` | FAILED (failures=3, errors=2), each a downstream mismatch | A truncated page is never refused by name (defect 4). |
| defect 5 reverted (`LlamaError(Exception)`) | FAILED: `"6127" does not match "scenario failed: LlamaError"` | caught |
| defect 4: population check removed | FAILED: `LlamaError not raised` | caught |
| defect 4: total-versus-questions check removed | FAILED: the key-count check fires instead of the expected `questions` message | caught, by the regex on the message |

## Defects

### Blocking at `6346237`: labelled and routed at `41c775a`

**1 (B2). The 17 queries' candidate rows are the evaluator's reading,
labelled `computed_by: "candidate"`.** See "B2 in one paragraph".

- **Status at `41c775a`: labelled and routed.** The rows now say
  `computed_by: "evaluator"` and count as could not judge for the product.
  The repair belongs to `claims-read`, `claims-query` and `llama-queries`,
  and the audit of that repair to `REVIEW-audit-llama-queries`. No longer
  blocking for this row. See "Re-audit at `41c775a`".
- **Failing caller:** Appendix D. It fails at `6346237`. At `41c775a` it
  passes under the label, and it fails again if the label is reverted
  (Appendix F).
- **Smallest correction (Appendix E):** change `_candidate_queries`'s label
  to `"computed_by": "evaluator"` (`llama.py:1789`) and correct the docstring
  (`llama.py:29-30`). That is 4 lines added and 3 removed. Two existing row
  test assertions (`test_llama.py:320`, `:393`) must then expect `evaluator`.
  In the corrected copy the row test, the B2 caller and records Appendix A
  all pass. This makes the gap visible but does not close it. Changing an
  existing test's expectation is a behaviour change (rule 3), and
  `llama.py`/`test_llama.py` are outside this row, so the decision belongs
  to the director.
- **The product gap:** the two capabilities listed under "B2 in one
  paragraph". Either the candidate reads the findings recipe and evaluates
  those predicates through public commands, or the director accepts the
  label. In the second case the llama receipt must record the 17 queries'
  candidates as "could not judge" for the product, because `case.llama`
  asks the product to "preserve 17 queries, 60 candidates". The shapes need
  no further repair.
- **Director decision (2026-12-23): both.** The director applied Appendix
  E's label in `llama.py` (`_candidate_queries` and the docstring) and
  changed `test_llama.py:320` and `:393` to expect `evaluator`. The two
  assertions were added by the row under audit (`d44cea8`) and stated
  something false, so correcting them weakens no acceptance case. Until the
  repair lands, the 17 queries' candidates count as "could not judge" for
  the product. `llama-candidate`'s check, "the candidate count reported
  computed_by candidate", is not met. It moves unchanged to row
  `llama-queries`. The director ordered the missing capability as three rows
  and an audit, placed after this row: `claims-read` (recipe rules that
  yield typed multi-attribute claims and metadata entities, with document
  filters, each/split/item, quantities and span suppression), `claims-query`
  (a public typed query command with ordered comparison, negation,
  target-valued filters and nested relations), `llama-queries` (the 17
  queries through that command, plus defects 2 and 4) and
  `REVIEW-audit-llama-queries`. `regex` is already a `ceek-corpus`
  dependency, so no new dependency is needed. `sep`, `mail`, `clients` and
  `research` now depend on `REVIEW-audit-llama-queries`. This row can close
  once its audit records B2 as labelled and routed.

### Non-blocking

2. **The row test cannot distinguish candidate results from relabelled
   evaluator results.** Owner: llama. `test_author_and_file_queries_all_five_shapes`
   compares the shape rows with `query_shape`'s and checks that each subject
   occurs somewhere in the argv log (`test_llama.py:380-392`). Both relabel
   plants pass all 10 tests. Correction: add a control with a candidate that
   answers wrongly, like the `fixes-select-empty` and `align-empty` wrappers
   in Appendix B, and require the labelled results to change. Routed to
   `llama-queries` at `41c775a`. Still open: both relabel plants pass at
   `41c775a`.
3. **A sealed claim's `exact` is still self-declared.** Owner:
   `REVIEW-cert-records` (recount), llama (ID relation). The repair relates
   `total` to the question and key record counts and `documents` to 72,134
   (`llama.py:1170-1190`). It cannot recount `exact`, because the manifest
   carries no answers to compare with the key. It does not check that key IDs
   match question IDs. Exact 0 and exact 2 over the same files are both
   accepted, and so are disjoint IDs. Until a recount exists, the receipt
   must recompute `exact` from the sealed row-42 audit itself.
4. **A truncated selection is not refused.** Owner: llama.
   `_CandidateRoot.select` and `groups` ask for at most 1,000,000 IDs or
   groups (`llama.py:1259`). They keep `total` but never compare it with the
   IDs or groups returned (`llama.py:1319`). At `LIMIT = 1` the results
   silently change, and only downstream test assertions notice. This is
   harmless at the declared 72,134 documents, but rule 4 asks that a limited
   page be named. Correction: refuse when `len(ids) != total` or
   `len(counts) != total_groups`. Routed to `llama-queries` at `41c775a`.
   Still open: `LIMIT = 1` gives the same failures at `41c775a`.
5. **The `known_keys` short-circuit answers without the candidate.** Owner:
   llama. If a key appears in no prepared document, `select` and `groups`
   return empty in Python (`llama.py:1310`, `:1329`). Python wrote the
   prepared set, so the answer is correct, but it is the evaluator's. It
   fired 0 times on the fixture. Nit.
6. **An absent shape subject is reported `NotSearched`, not named.** Owner:
   llama. Issue 999, `absent.c` and `nobody` are not in the inputs, yet each
   gives `NotSearched` 0, exactly like a real subject with no edges. Nit.
7. **The sealed manifest is checked after all candidate work.** Owner:
   llama. The Appendix C manifest is refused only after 86 candidate calls
   (`llama.py:2577`). Nit.
8. **No code turns `evaluator` into "could not judge".** Owner: llama
   (`llama-queries`). The could-not-judge reading of the 17 queries is
   recorded here and in the director's decision. `measure`, the scenario
   CLI and the trials summary carry only the label, and neither `llama.py`
   nor `trials.py` has a verdict. A receipt reader must map `evaluator` to
   could not judge until `llama-queries` replaces the label. Nit. Found at
   `41c775a`.

Records defects 2, 3 and 6–10 belong to other owners and were not rerun.

## Boundaries

- **The fixtures are small and synthetic:** 3 manual files, 4 issues and 3
  changes, with 17 records read. Nothing here ran at the declared 72,134
  documents, 17 queries' 60 candidates or the five audited mismatches. Those
  belong to `REVIEW-cert-records` under `HUMAN-data`.
- **"Computed by the candidate" is judged by dependence.** A labelled result
  counts as the candidate's here if a candidate command naming its subject
  ran, a wrongly answering candidate changes it, and a Python-only change
  does not. The shapes meet all three. The query candidates fail the third.
  At `41c775a` they no longer claim to be the candidate's, which is what
  closes this row.
- **The re-audit reran, it did not re-derive.** At `41c775a` the Appendix
  A–D scripts were rerun unchanged, as recorded, along with records
  Appendix A. The only new script is
  Appendix F. It is the planted violation for the label: reverted to
  `candidate`, the label is caught by the B2 caller and the row test.
- **Preparation is the evaluator's in both halves.** The director's
  suggestion allowed prepared edge documents built from GitHub's own fields.
  For the shapes that is a restructuring with no reading. For the queries it
  is the recipe reading itself, which is why the two halves get different
  verdicts.
- **The product check is lexical.** The grep cannot rule out an answer
  encoded indirectly.
- The `trials.py` boundaries in `rewrite/audits/runners.md` still apply.

## Not done in this audit

- No real or private corpus, sealed row-42 audit or registered input was
  used. None is available to a worker.
- The records Appendix A caller was not rerun with
  `CEEK_LLAMA_BINARY=/bin/false`, because the session refused the command.
  The `/bin/false` plant on the shape test (Appendix B) covers that check.
  At `41c775a` the session refused it again, and the Appendix B plant again
  failed with `candidate command exited with code 1`.
- `node --test rewrite/ui/test.mjs` was not run. No UI file is in scope.
- This row repaired nothing. It may change only this file. The label at
  `41c775a` is the director's change, not this row's.
- The 17 queries' candidates were not judged for the product. Under the
  director's decision they are could not judge until `llama-queries`.

## Line delta

Source: 0 lines. Tests: 0 lines. Only this file changed, in both passes.
Each commit body records its line count. The appendices are the scripts
that were run, reproduced verbatim. Appendix F was added by the re-audit.

## Appendix A: who computes what (`/tmp/llama-audit/scripts/boundary.py`)

```python
"""Who computes each llama result.  Run from the repository root:
    python3 -I /tmp/llama-audit/scripts/boundary.py

Runs measure() once on the row test's own fixture through a wrapper that logs
every candidate argv, and instruments (without changing) the evaluator-side
helpers that _CandidateRoot/_CandidateQuery call.  Prints one JSON object.
"""

import json
import os
import sys
import tempfile
from collections import Counter
from pathlib import Path

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / "quality/rewrite"))
import llama  # noqa: E402
import test_llama  # noqa: E402

BIN = Path(os.environ.get("CEEK_LLAMA_BINARY", ROOT / "rewrite/target/debug/ceek"))

counts = Counter()
short_circuits = []

orig_select = llama._CandidateRoot.select
orig_groups = llama._CandidateRoot.groups
orig_compare = llama._compare
orig_extract = llama.extract_records


def select(self, fields, limit=None):
    if any(str(k) not in self.known_keys for k in fields):
        short_circuits.append(["select", self.name, sorted(map(str, fields))])
    return orig_select(self, fields, limit)


def groups(self, fields, by, limit=None):
    if by not in self.known_keys or any(str(k) not in self.known_keys for k in fields):
        short_circuits.append(["groups", self.name, by, sorted(map(str, fields))])
    return orig_groups(self, fields, by, limit)


def compare(actual, op, expected):
    counts[f"python _compare {op}"] += 1
    return orig_compare(actual, op, expected)


def extract(docs, recipe):
    records = orig_extract(docs, recipe)
    counts["python extract_records calls"] += 1
    counts["python extract_records records"] += len(records)
    return records


llama._CandidateRoot.select = select
llama._CandidateRoot.groups = groups
llama._compare = compare
llama.extract_records = extract

with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    log = tmp / "argv.log"
    wrapper = tmp / "ceek"
    wrapper.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\nexec "{BIN}" "$@"\n')
    wrapper.chmod(0o755)
    f = test_llama.LlamaFixture(tmp / "in")
    result = llama.measure(
        wrapper, manual=f.manual, discussions=f.discussions,
        recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
        workdir=tmp / "work", shape_subjects=test_llama.SUBJECTS,
    )
    calls = [c.replace(str(tmp), "$T") for c in log.read_text().splitlines()]
    recipe = json.loads((tmp / "work/query-records-recipe.json").read_text())
    graph_recipe = json.loads((tmp / "work/discussions-graph-recipe.json").read_text())

    # Strict subject check: a --field KEY=SUBJECT argument on a select call.
    shape_keys = {"one_hop": "issue_number", "empty": "issue_number",
                  "by_a_file": "file", "files_of_an_issue": "issue_number",
                  "openers": "author"}
    strict = {}
    for shape, subject in test_llama.SUBJECTS.items():
        value = str(next(iter(subject.values())))
        arg = f"--field {shape_keys[shape]}={value}"
        strict[shape] = [c for c in calls if " select " in f" {c} " and arg in c
                         and "discussions-graph-root" in c]

    # Are the candidate rows the evaluator's records, byte for byte?
    records = orig_extract(llama.load_manual(f.manual), test_llama.RECIPE)
    queries = llama.load_queries(test_llama.QUERIES)
    reference = {name: llama.evaluate_query(q, records) for name, q in queries.items()}
    rows = result["manual"]["candidates"]["rows"]
    same_rows = {name: rows[name] == reference[name] for name in queries}
    attrs_from_records = all(
        any(row["attributes"] == {k: v for k, v in r["attributes"].items() if v is not None}
            and row["citations"] == r["provenance"] for r in records)
        for name in rows for row in rows[name])

    report = {
        "binary": str(BIN),
        "candidate_calls": len(calls),
        "subcommands": dict(Counter(c.split()[2] for c in calls)),
        "shape_computed_by": {s: result["discussions"]["shapes"][s]["computed_by"] for s in llama.SHAPES},
        "shape_counts": {s: result["discussions"]["shapes"][s]["count"] for s in llama.SHAPES},
        "shape_subject_selects": {s: len(v) for s, v in strict.items()},
        "shape_subject_example": {s: (v[0] if v else None) for s, v in strict.items()},
        "candidates": {k: result["manual"]["candidates"][k] for k in ("computed_by", "count")},
        "nonzero_per_query": {k: v for k, v in result["manual"]["candidates"]["per_query"].items() if v},
        "query_records_recipe_rules": len(recipe["rules"]),
        "query_records_recipe_fields": recipe["ontology"]["fields"],
        "graph_recipe_rules": len(graph_recipe["rules"]),
        "rows_equal_evaluator_reference": all(same_rows.values()),
        "row_attributes_and_citations_are_extract_records_output": attrs_from_records,
        "evaluator_counters": dict(counts),
        "known_key_short_circuits": len(short_circuits),
        "short_circuit_examples": short_circuits[:6],
    }
    print(json.dumps(report, indent=1, sort_keys=True))
```

Output at `6346237` (the binary path shortened):

```text
"candidate_calls": 86,
"candidates": {"computed_by": "candidate", "count": 2},
"evaluator_counters": {"python _compare eq": 3, "python _compare lt": 13,
  "python extract_records calls": 1, "python extract_records records": 17},
"graph_recipe_rules": 0, "known_key_short_circuits": 0,
"nonzero_per_query": {"default-via-member": 1, "option-default-via-member": 1},
"query_records_recipe_fields": {"record.placeholder": "Many"},
"query_records_recipe_rules": 0,
"row_attributes_and_citations_are_extract_records_output": true,
"rows_equal_evaluator_reference": true,
"shape_computed_by": {all five: "candidate"},
"shape_counts": {"by_a_file": 1, "empty": 0, "files_of_an_issue": 2, "one_hop": 1, "openers": 1},
"shape_subject_example": {
  "by_a_file": "--root $T/work/discussions-graph-root select --field file=src/b.c --field kind=touches --limit 1000000",
  "empty": "--root $T/work/discussions-graph-root select --field issue_number=102 --field kind=fixes --limit 1000000",
  "files_of_an_issue": "--root $T/work/discussions-graph-root select --field issue_number=101 --field kind=fixes --limit 1000000",
  "one_hop": "--root $T/work/discussions-graph-root select --field issue_number=101 --field kind=fixes --limit 1000000",
  "openers": "--root $T/work/discussions-graph-root select --field author=alice --field kind=reported --limit 1000000"},
"shape_subject_selects": {all five: 1},
"subcommands": {"align": 19, "ask": 4, "build": 4, "groups": 4, "map": 2,
  "open-document": 23, "read": 4, "select": 26}
```

## Appendix B: planted controls (`/tmp/llama-audit/scripts/plant.py`)

```python
"""Planted controls for REVIEW-audit-llama.

Run from the repository root:  python3 -I /tmp/llama-audit/scripts/plant.py OUT
Each plant extracts quality/rewrite and tutorial/llama at HEAD (git archive)
into OUT/<plant>, applies exact replacements (each must match once), and runs
the named unittest target there with CEEK_LLAMA_BINARY set (the lane binary,
/bin/false, or a perturbing wrapper written into OUT).  One line per plant.
"""

import io
import os
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path.cwd()
BIN = ROOT / "rewrite/target/debug/ceek"
OUT = Path(sys.argv[1])
OUT.mkdir()

# A candidate that answers one class of command wrongly.  If a result marked
# computed_by candidate really comes from the candidate, this must change it.
PERTURB = """#!/usr/bin/python3 -I
import json, subprocess, sys
argv = sys.argv[1:]
proc = subprocess.run([{bin!r}, *argv], capture_output=True)
out = proc.stdout
if proc.returncode == 0 and {match}:
    data = json.loads(out)
    {edit}
    out = (json.dumps(data) + "\\n").encode()
sys.stdout.buffer.write(out)
sys.stderr.buffer.write(proc.stderr)
sys.exit(proc.returncode)
"""


def perturber(name, match, edit):
    path = OUT / f"perturb-{name}"
    path.write_text(PERTURB.format(bin=str(BIN), match=match, edit=edit))
    path.chmod(0o755)
    return str(path)


FIXES_EMPTY = perturber(
    "fixes-select-empty",
    "'select' in argv and 'kind=fixes' in argv",
    "data['ids'] = []; data['total'] = 0",
)
ALIGN_EMPTY = perturber(
    "align-no-candidates",
    "'align' in argv",
    "data['candidates'] = []",
)

SHAPE_TEST = ["test_llama.LlamaTests.test_author_and_file_queries_all_five_shapes"]
COUNT_TEST = ["test_llama.LlamaTests.test_conflicting_defaults_repeat_penalty_traced_through_readme_server_source_and_pr_6127"]
ALL = ["discover", "-s", "quality/rewrite", "-p", "test_llama.py"]

PLANTS = [
    # name, [(file, old, new)], unittest target, binary
    ("control-none", [], ALL, str(BIN)),
    ("records-appendix-d-bin-false", [], SHAPE_TEST, "/bin/false"),
    ("candidate-fixes-select-empty", [], SHAPE_TEST, FIXES_EMPTY),
    ("candidate-align-empty", [], COUNT_TEST, ALIGN_EMPTY),
    # Shapes taken from the evaluator and relabelled; candidate commands still run.
    ("shapes-from-evaluator-relabelled", [(
        "llama.py",
        '    shapes = discussions_candidate["shapes"]\n',
        '    shapes = {s: dict(query_shape(disc, s, subjects[s]), computed_by="candidate") for s in SHAPES}\n',
    )], ALL, str(BIN)),
    # Candidates taken from the evaluator and relabelled; candidate root still built.
    ("candidates-from-evaluator-relabelled", [(
        "llama.py",
        '        rows = evaluator.evaluate(query)\n',
        '        rows = evaluate_query(query, records)\n',
    )], ALL, str(BIN)),
    # The evaluator's reading decides the candidate rows.
    ("evaluator-reading-drops-code_default", [(
        "llama.py",
        '    records = extract_records(docs, recipe)\n    documents = []\n',
        '    records = [r for r in extract_records(docs, recipe) if r["type"] != "code_default"]\n    documents = []\n',
    )], COUNT_TEST, str(BIN)),
    # The evaluator's ordered comparison decides the candidate rows.
    ("evaluator-compare-inverted-in-filter", [(
        "llama.py",
        '                if _compare(actual, op, expected):\n                    ids, _ = self.root.select({"rtype": type_name, key: raw})\n',
        '                if not _compare(actual, op, expected):\n                    ids, _ = self.root.select({"rtype": type_name, key: raw})\n',
    )], COUNT_TEST, str(BIN)),
    # A select page of one: is truncation refused or silent?
    ("select-limit-one", [(
        "llama.py", '    LIMIT = 1_000_000\n', '    LIMIT = 1\n',
    )], ALL, str(BIN)),
    # Defect 5 repair reverted.
    ("defect5-reverted", [(
        "llama.py", 'class LlamaError(TrialError):\n', 'class LlamaError(Exception):\n',
    )], ["test_llama.LlamaTests.test_trials_keeps_llama_refusal_reason"], str(BIN)),
    # Defect 4 repair: population check removed.
    ("defect4-population-check-removed", [(
        "llama.py",
        '    if documents != FULL_HISTORY_POPULATION:\n',
        '    if False:\n',
    )], ["test_llama.LlamaTests.test_missing_sealed_audit_refused_for_full_history_claim"], str(BIN)),
    # Defect 4 repair: question-count relation removed.
    ("defect4-total-vs-questions-removed", [(
        "llama.py",
        '    if total != question_count:\n',
        '    if False:\n',
    )], ["test_llama.LlamaTests.test_missing_sealed_audit_refused_for_full_history_claim"], str(BIN)),
]

archive = subprocess.run(["git", "archive", "HEAD", "quality/rewrite", "tutorial/llama"],
                         cwd=ROOT, capture_output=True, check=True).stdout
for name, edits, target, binary in PLANTS:
    copy = OUT / name
    copy.mkdir()
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(copy, filter="data")
    applied = True
    for file, old, new in edits:
        path = copy / "quality/rewrite" / file
        text = path.read_text(encoding="utf-8")
        if text.count(old) != 1:
            print(f"{name}: PLANT NOT APPLIED (matches={text.count(old)})")
            applied = False
            break
        path.write_text(text.replace(old, new), encoding="utf-8")
    if not applied:
        continue
    cwd = copy if target[0] == "discover" else copy / "quality/rewrite"
    env = dict(os.environ, CEEK_LLAMA_BINARY=binary)
    proc = subprocess.run([sys.executable, "-m", "unittest", *target], cwd=cwd,
                          capture_output=True, text=True, env=env)
    last = []
    for line in proc.stderr.splitlines():
        if line.startswith(("OK", "FAILED", "Ran ", "FAIL:", "ERROR:")) or "Error:" in line:
            if line not in last:
                last.append(line[:200])
    print(f"{name}: exit {proc.returncode} {' | '.join(last)}")
```

Output at `6346237` (long test names shortened to `…`):

```text
control-none: exit 0 Ran 10 tests in 5.317s | OK
records-appendix-d-bin-false: exit 1 ERROR: test_author_and_file_queries_all_five_shapes (…) | llama.LlamaError: candidate command exited with code 1 | Ran 1 test in 0.016s | FAILED (errors=1)
candidate-fixes-select-empty: exit 1 FAIL: … (shape='one_hop') | AssertionError: Lists differ: [] != [{'kind': 'change', 'number': 6127, …}] | FAIL: … (shape='by_a_file') | … | FAIL: … (shape='files_of_an_issue') | … | FAIL: … (shape='openers') | AssertionError: Lists differ: [] != [{'kind': 'person', 'login': 'frank'}] | Ran 1 test in 5.129s | FAILED (failures=4)
candidate-align-empty: exit 1 FAIL: test_conflicting_defaults_repeat_penalty_… | AssertionError: 0 != 1 | Ran 1 test in 3.947s | FAILED (failures=1)
shapes-from-evaluator-relabelled: exit 0 Ran 10 tests in 6.651s | OK
candidates-from-evaluator-relabelled: exit 0 Ran 10 tests in 2.815s | OK
evaluator-reading-drops-code_default: exit 1 FAIL: test_conflicting_defaults_repeat_penalty_… | AssertionError: 0 != 1 | Ran 1 test in 0.629s | FAILED (failures=1)
evaluator-compare-inverted-in-filter: exit 1 FAIL: test_conflicting_defaults_repeat_penalty_… | AssertionError: 0 != 1 | Ran 1 test in 0.548s | FAILED (failures=1)
select-limit-one: exit 1 ERROR: test_audited_mismatches_… | llama.LlamaError: mismatch audit entry 1 does not match a candidate row | ERROR: test_runnable_case_… | trials.TrialError: mismatch audit entry 1 does not match a candidate row | FAIL: test_author_and_file_queries_all_five_shapes (…) (shape='files_of_an_issue') | … | AssertionError: 0 != 2 | FAIL: test_conflicting_defaults_repeat_penalty_… | AssertionError: 0 != 1 | Ran 10 tests in 3.925s | FAILED (failures=3, errors=2)
defect5-reverted: exit 1 FAIL: test_trials_keeps_llama_refusal_reason (…) | trials.TrialError: scenario failed: LlamaError | AssertionError: "6127" does not match "scenario failed: LlamaError" | Ran 1 test in 0.200s | FAILED (failures=1)
defect4-population-check-removed: exit 1 FAIL: test_missing_sealed_audit_refused_for_full_history_claim (…) | AssertionError: LlamaError not raised | Ran 1 test in 0.735s | FAILED (failures=1)
defect4-total-vs-questions-removed: exit 1 FAIL: test_missing_sealed_audit_refused_for_full_history_claim (…) | llama.LlamaError: sealed audit key count 2 does not match total 3 | AssertionError: "questions" does not match "sealed audit key count 2 does not match total 3" | Ran 1 test in 0.769s | FAILED (failures=1)
```

## Appendix C: integrated reproducer (`/tmp/llama-audit/scripts/repro.py`)

```python
"""Integrated reproducer for REVIEW-audit-llama.

Run from the repository root:  python3 -I /tmp/llama-audit/scripts/repro.py OUT
OUT must not exist.  Fixtures come from test_llama's own writers.  The scenario
is driven through its explicit CLI (python3 quality/rewrite/llama.py measure)
on the complete fixture and incomplete variants, then through trials.run for a
refusal (defect 5), then full_history_claim on sealed manifests (defect 4).
Prints one JSON object.
"""

import hashlib
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path.cwd()
QR = ROOT / "quality/rewrite"
sys.path.insert(0, str(QR))
import test_llama  # noqa: E402
from llama import FULL_HISTORY_POPULATION, LlamaError, full_history_claim, write_case  # noqa: E402
from trials import TrialError, run  # noqa: E402

BIN = ROOT / "rewrite/target/debug/ceek"
OUT = Path(sys.argv[1])
OUT.mkdir()
LOG = OUT / "argv.log"
RECIPE = ROOT / "tutorial/llama/llama-cpp-findings.recipe.toml"
QUERIES = ROOT / "tutorial/llama/queries"
wrapper = OUT / "logged-ceek"
wrapper.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{LOG}"\nexec "{BIN}" "$@"\n')
wrapper.chmod(0o755)
report = {"binary_sha256": hashlib.sha256(BIN.read_bytes()).hexdigest()}
sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()


def cli(*args):
    proc = subprocess.run(["python3", str(QR / "llama.py"), *[str(a) for a in args]],
                          cwd=ROOT, capture_output=True, text=True)
    body = json.loads(proc.stdout) if proc.returncode == 0 else None
    return proc.returncode, body, (proc.stderr.strip().splitlines()[-1:] or [""])[0]


def llama(name, binary=wrapper, discussions=None, manual=None, subjects=None, sealed=None):
    d = OUT / f"llama-{name}"
    f = test_llama.LlamaFixture(d / "in")
    if discussions is not None:
        test_llama._write_json(f.discussions, discussions(test_llama._discussions()))
    if manual is not None:
        test_llama._write_jsonl(f.manual, manual(test_llama._manual_records()))
    if subjects is not None:
        test_llama._write_json(f.subjects, subjects)
    args = ["measure", "--binary", binary, "--manual", f.manual, "--discussions", f.discussions,
            "--recipe", RECIPE, "--queries", QUERIES, "--workdir", d / "work", "--subjects", f.subjects]
    if sealed is not None:
        args += ["--sealed-audit", sealed(d)]
    before = len(LOG.read_text().splitlines()) if LOG.exists() else 0
    code, obs, err = cli(*args)
    calls = LOG.read_text().splitlines()[before:] if LOG.exists() else []
    if obs is None:
        return {"exit": code, "stderr": err, "candidate_calls": len(calls)}
    shapes = obs["discussions"]["shapes"]
    return {
        "exit": code,
        "candidate_calls": len(calls),
        "repeat_penalty": [obs["manual"]["repeat_penalty"]["documentation"]["value"],
                           obs["manual"]["repeat_penalty"]["server"]["member"],
                           obs["manual"]["repeat_penalty"]["source"]["value"],
                           obs["manual"]["repeat_penalty"]["conflict"]],
        "queries": obs["manual"]["queries"]["count"],
        "candidates": [obs["manual"]["candidates"]["computed_by"], obs["manual"]["candidates"]["count"]],
        "audited_mismatches": obs["manual"]["audited_mismatches"]["status"],
        "shapes": {s: [shapes[s]["computed_by"], shapes[s]["status"], shapes[s]["count"]] for s in shapes},
        "quote_fields": obs["discussions"]["field_only_quote_fields"],
        "full_history": {k: obs["full_history"].get(k) for k in ("status", "claimed", "documents", "exact", "total")},
    }


def seal(d, *, documents, questions, key, exact, total, name="sealed"):
    s = d / name
    s.mkdir(parents=True)
    q = test_llama._write_jsonl(s / "q.jsonl", [{"id": i} for i in questions])
    k = test_llama._write_jsonl(s / "k.jsonl", [{"id": i} for i in key])
    src = s / "src.jsonl"
    src.write_text('{"id":"d"}\n' * documents)
    return test_llama._write_json(s / "audit.json", {
        "sealed": True, "documents": documents,
        "questions": {"path": q.name, "sha256": sha(q)},
        "key": {"path": k.name, "sha256": sha(k)},
        "source": {"path": src.name, "sha256": sha(src), "documents": documents},
        "result": {"exact": exact, "total": total},
    })


def without_6127(d):
    return dict(d, changes=[c for c in d["changes"] if c["number"] != 6127])


def without_fix_edges(d):
    # Every change keeps its files but closes no issue.
    return dict(d, changes=[dict(c, closingIssuesReferences={"nodes": []}) for c in d["changes"]])


report["cli"] = {
    "complete_logged": llama("complete"),
    "appendix_c_inflated_seal_1000_of_2q_3docs": llama(
        "inflated-seal",
        sealed=lambda d: seal(d, documents=3, questions=["q1", "q2"], key=["q1", "q2"], exact=1000, total=1000)),
    "change_6127_removed": llama("no-6127", discussions=without_6127),
    "server_removed": llama("no-server", manual=lambda rs: [r for r in rs if "server.cpp" not in r["id"]]),
    "fix_edges_removed": llama("no-fixes", discussions=without_fix_edges),
    "unknown_subjects": llama("unknown-subjects", subjects={
        "one_hop": {"issue": 999}, "empty": {"issue": 998}, "by_a_file": {"file": "absent.c"},
        "files_of_an_issue": {"issue": 997}, "openers": {"person": "nobody"}}),
}
log = LOG.read_text().splitlines()
report["cli"]["complete_logged"]["subcommands"] = sorted({line.split()[2] for line in log})

# ---------------------------------------------------------------- defect 5
d5 = OUT / "trial-refusal"
f = test_llama.LlamaFixture(d5 / "in")
test_llama._write_json(f.discussions, without_6127(test_llama._discussions()))
files = write_case(d5 / "case", candidate_binary=BIN, candidate_revision="2" * 40,
                   manual=f.manual, discussions=f.discussions, recipe=RECIPE,
                   queries=QUERIES, subjects=f.subjects, ceilings=test_llama.CEILINGS)
try:
    run(files["candidate"], files["case"], files["assets"], files["grant"],
        d5 / "trial-out", ceilings=test_llama.CEILINGS)
    report["defect5_trials_refusal"] = "completed"
except TrialError as error:
    report["defect5_trials_refusal"] = f"{type(error).__name__}: {error}"

# ---------------------------------------------------------------- defect 4
d4 = OUT / "seals"
N = FULL_HISTORY_POPULATION


def claim(name, **kw):
    try:
        c = full_history_claim(seal(d4, name=name, **kw))
        return {k: c.get(k) for k in ("status", "documents", "exact", "total")}
    except LlamaError as error:
        return f"refused: {error}"


report["defect4"] = {
    "population_3": claim("pop3", documents=3, questions=["q1", "q2"], key=["q1", "q2"], exact=2, total=2),
    "total_1000_over_2_questions": claim("t1000", documents=N, questions=["q1", "q2"], key=["q1", "q2"], exact=1000, total=1000),
    "valid_2_of_2": claim("ok", documents=N, questions=["q1", "q2"], key=["q1", "q2"], exact=2, total=2),
    "exact_0_of_2_same_files": claim("exact0", documents=N, questions=["q1", "q2"], key=["q1", "q2"], exact=0, total=2),
    "key_ids_disjoint_from_questions": claim("disjoint", documents=N, questions=["q1", "q2"], key=["x", "y"], exact=2, total=2),
}

print(json.dumps(report, indent=1, sort_keys=True))
```

Its output is tabulated in "Complete against incomplete evidence". The
binary digest it printed was `885bc1e0…aeaae`, and the complete run's
subcommands were `align`, `ask`, `build`, `groups`, `map`,
`open-document`, `read` and `select`.

## Appendix D: B2 failing caller (`/tmp/llama-audit/scripts/b2_caller.py`)

```python
"""B2 failing caller. Run from the repository root:
    python3 -I /tmp/llama-audit/scripts/b2_caller.py -v

A result marked computed_by "candidate" must not change when only the
evaluator changes and the candidate binary stays the same.  Here the
evaluator's recipe reading (extract_records) drops one record type.
"""

import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / "quality/rewrite"))
import llama  # noqa: E402
import test_llama  # noqa: E402

BIN = ROOT / "rewrite/target/debug/ceek"


def candidates(tmp: Path, name: str) -> dict:
    f = test_llama.LlamaFixture(tmp / name / "in")
    result = llama.measure(
        BIN, manual=f.manual, discussions=f.discussions,
        recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
        workdir=tmp / name / "work", shape_subjects=test_llama.SUBJECTS,
    )
    return result["manual"]["candidates"]


class B2(unittest.TestCase):
    def test_candidate_count_does_not_follow_the_evaluator(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            before = candidates(tmp, "a")
            original = llama.extract_records
            llama.extract_records = lambda docs, recipe: [
                r for r in original(docs, recipe) if r["type"] != "code_default"]
            try:
                after = candidates(tmp, "b")
            finally:
                llama.extract_records = original
            if before["computed_by"] == "candidate":
                self.assertEqual(before["per_query"], after["per_query"])


if __name__ == "__main__":
    unittest.main()
```

At `6346237`: `FAILED (failures=1)`. `per_query["default-via-member"]` goes
from 1 to 0.

## Appendix E: smallest correction, tested in a copy (`/tmp/llama-audit/scripts/b2_fix.py`)

```python
"""Smallest B2 correction, tested in a disposable copy.

Run from the repository root:  python3 -I /tmp/llama-audit/scripts/b2_fix.py OUT
Extracts quality/rewrite and tutorial/llama at HEAD into OUT, links the lane
binary at OUT/rewrite/target/debug/ceek, applies the exact replacements below
(each must match once), then runs the row test and the B2 caller in OUT.
"""

import io
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path.cwd()
OUT = Path(sys.argv[1])
OUT.mkdir()
archive = subprocess.run(["git", "archive", "HEAD", "quality/rewrite", "tutorial/llama"],
                         cwd=ROOT, capture_output=True, check=True).stdout
with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
    tar.extractall(OUT, filter="data")
(OUT / "rewrite/target/debug").mkdir(parents=True)
(OUT / "rewrite/target/debug/ceek").symlink_to(ROOT / "rewrite/target/debug/ceek")

EDITS = [
    ("llama.py",
     '    return {\n        "computed_by": "candidate",\n        "count": sum(per_query.values()),\n',
     '    # extract_records reads the recipe here; the candidate stores and filters.\n'
     '    return {\n        "computed_by": "evaluator",\n        "count": sum(per_query.values()),\n'),
    ("llama.py",
     '  and rows are the candidate\'s, so ``candidates`` says\n  ``computed_by: "candidate"``.',
     '  are evaluated partly in Python and the rows are this module\'s reading, so\n'
     '  ``candidates`` says ``computed_by: "evaluator"``.'),
    ("test_llama.py",
     '        self.assertEqual(candidates["computed_by"], "candidate")\n',
     '        self.assertEqual(candidates["computed_by"], "evaluator")\n'),
    ("test_llama.py",
     '        self.assertEqual(measured["manual"]["candidates"]["computed_by"], "candidate")\n',
     '        self.assertEqual(measured["manual"]["candidates"]["computed_by"], "evaluator")\n'),
]
for file, old, new in EDITS:
    path = OUT / "quality/rewrite" / file
    text = path.read_text(encoding="utf-8")
    if text.count(old) != 1:
        sys.exit(f"edit not applied to {file} (matches={text.count(old)})")
    path.write_text(text.replace(old, new), encoding="utf-8")

subprocess.run(["git", "diff", "--no-index", "--stat", str(ROOT / "quality/rewrite/llama.py"),
                str(OUT / "quality/rewrite/llama.py")])
subprocess.run(["git", "diff", "--no-index", "--stat", str(ROOT / "quality/rewrite/test_llama.py"),
                str(OUT / "quality/rewrite/test_llama.py")])
for argv in ([sys.executable, "-m", "unittest", "discover", "-s", "quality/rewrite", "-p", "test_llama.py"],
             [sys.executable, "-I", "/tmp/llama-audit/scripts/b2_caller.py"],
             [sys.executable, "-I", "/tmp/llama-audit/scripts/b1_caller.py"]):
    proc = subprocess.run(argv, cwd=OUT, capture_output=True, text=True)
    lines = [l for l in proc.stderr.splitlines() if l.startswith(("Ran ", "OK", "FAILED"))]
    print(" ".join(argv[1:]), "->", " | ".join(lines), "exit", proc.returncode)
```

Output at `6346237`:

```text
 …/quality/rewrite/llama.py        | 7 ++++---
 1 file changed, 4 insertions(+), 3 deletions(-)
 …/quality/rewrite/test_llama.py   | 4 ++--
 1 file changed, 2 insertions(+), 2 deletions(-)
-m unittest discover -s quality/rewrite -p test_llama.py -> Ran 10 tests in 5.926s | OK exit 0
-I /tmp/llama-audit/scripts/b2_caller.py -> Ran 1 test in 1.184s | OK exit 0
-I /tmp/llama-audit/scripts/b1_caller.py -> Ran 1 test in 0.741s | OK exit 0
```

## Appendix F: label control, re-audit at `41c775a` (`/tmp/llama-reaudit/scripts/label_plant.py`)

Output:

```text
head: {"before": {"computed_by": "evaluator", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}, "after_python_reading_only": {"computed_by": "evaluator", "count": 0, "nonzero": {}}}
label-reverted-to-candidate b2_caller: exit 1 FAIL: test_candidate_count_does_not_follow_the_evaluator (__main__.B2.test_candidate_count_does_not_follow_the_evaluator) | AssertionError: {... 'default-via-member': 1 ...} != {... 'default-via-member': 0 ...} | Ran 1 test | FAILED (failures=1)
label-reverted-to-candidate row test: exit 1 FAIL: test_author_and_file_queries_all_five_shapes | AssertionError: 'candidate' != 'evaluator' | FAIL: test_conflicting_defaults_repeat_penalty_traced_through_readme_server_source_and_pr_6127 | Ran 10 tests | FAILED (failures=2)
```

The assertion text is shortened where unittest shortened it, and timings are omitted.

```python
"""B2 label control for the REVIEW-audit-llama re-audit.

Run from the repository root:
    python3 -I /tmp/llama-reaudit/scripts/label_plant.py OUT

1. At HEAD, print the 17 queries' label and per_query counts before and after
   the Appendix D change (extract_records drops code_default records), so the
   OK from Appendix D is shown to come from the label, not from the count.
2. Extract quality/rewrite and tutorial/llama at HEAD into OUT/<plant>, link
   the lane binary at OUT/<plant>/rewrite/target/debug/ceek, apply one exact
   replacement (it must match once) and run the Appendix D caller and the row
   test there.  The plant reverts the director's label to "candidate".
"""

import io
import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path.cwd()
BIN = ROOT / "rewrite/target/debug/ceek"
OUT = Path(sys.argv[1])
OUT.mkdir()
B2_CALLER = "/tmp/llama-audit/scripts/b2_caller.py"

sys.path.insert(0, str(ROOT / "quality/rewrite"))
import llama  # noqa: E402
import test_llama  # noqa: E402


def candidates(tmp: Path, name: str) -> dict:
    f = test_llama.LlamaFixture(tmp / name / "in")
    result = llama.measure(
        BIN, manual=f.manual, discussions=f.discussions,
        recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
        workdir=tmp / name / "work", shape_subjects=test_llama.SUBJECTS,
    )
    c = result["manual"]["candidates"]
    return {"computed_by": c["computed_by"], "count": c["count"],
            "nonzero": {k: v for k, v in c["per_query"].items() if v}}


with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    before = candidates(tmp, "a")
    original = llama.extract_records
    llama.extract_records = lambda docs, recipe: [
        r for r in original(docs, recipe) if r["type"] != "code_default"]
    try:
        after = candidates(tmp, "b")
    finally:
        llama.extract_records = original
print("head:", json.dumps({"before": before, "after_python_reading_only": after}))

PLANTS = [
    ("label-reverted-to-candidate", (
        "llama.py",
        '    return {\n        "computed_by": "evaluator",\n        "count": sum(per_query.values()),\n',
        '    return {\n        "computed_by": "candidate",\n        "count": sum(per_query.values()),\n',
    )),
]

archive = subprocess.run(["git", "archive", "HEAD", "quality/rewrite", "tutorial/llama"],
                         cwd=ROOT, capture_output=True, check=True).stdout
for name, (file, old, new) in PLANTS:
    copy = OUT / name
    copy.mkdir()
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(copy, filter="data")
    (copy / "rewrite/target/debug").mkdir(parents=True)
    (copy / "rewrite/target/debug/ceek").symlink_to(BIN)
    path = copy / "quality/rewrite" / file
    text = path.read_text(encoding="utf-8")
    if text.count(old) != 1:
        print(f"{name}: PLANT NOT APPLIED (matches={text.count(old)})")
        continue
    path.write_text(text.replace(old, new), encoding="utf-8")
    for label, argv in (
        ("b2_caller", [sys.executable, "-I", B2_CALLER]),
        ("row test", [sys.executable, "-m", "unittest", "discover", "-s",
                      "quality/rewrite", "-p", "test_llama.py"]),
    ):
        proc = subprocess.run(argv, cwd=copy, capture_output=True, text=True)
        last = []
        for line in proc.stderr.splitlines():
            if line.startswith(("OK", "FAILED", "Ran ", "FAIL:", "ERROR:")) or "Error:" in line:
                if line[:200] not in last:
                    last.append(line[:200])
        print(f"{name} {label}: exit {proc.returncode} {' | '.join(last)}")
```
