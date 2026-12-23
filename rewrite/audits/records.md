# Audit of the four record workflows

Row `REVIEW-audit-records`. This audit reruns the evidence of the four
preceding rows (`quic`, `llama`, `congress` and `cityhall`). It then drives
each scenario through its explicit CLI on the row tests' own small fixtures,
once with complete evidence and again with evidence removed. It plants one
fault per runner in a disposable copy and checks that no expected answer
reaches the product. **This audit gives no case credit.** No model, judge,
network, private corpus or registered input was used. Only this file was
changed.

**Verdict: passed at `1a03cdb`. Blocker B1 is closed as a silent
substitution. The product gap it exposed is routed to `llama-candidate` and
`REVIEW-audit-llama`.**

The first run at `cd918fa` failed with B1:

- **B1.** The llama runner computes the five field-only query shapes, the
  17 queries' candidate rows and their count in Python (`llama.py`). The
  candidate binary never computes them. Its trial summary reports them
  beside the product's results, with product-style statuses (`Stated`,
  `NotSearched`), and nothing says who computed them. A receipt built on
  that summary would credit the candidate for work the evaluator did.
  Appendix A is the failing caller. Appendix B is the smallest correction,
  tested in a disposable copy.

At `1a03cdb` the director's label is in `llama.py`. Each shape result and
`candidates` carry `computed_by: "evaluator"`, in the full result and in
the redacted summary. The Appendix A caller now passes (see "Re-verification
at `1a03cdb`"). So the substitution is named, not silent, and B1 is closed
as a rule-4 defect. **The label is not case credit.** The product still
computes neither the shapes nor the candidates. Until `llama-candidate`
lands and `REVIEW-audit-llama` passes, those llama results are "could not
judge" for the product.

Non-blocking defects 2–10 stay open with named owners. Defects 4 and 5 are
now ordered into `llama-candidate`. Each one either narrows what a later
receipt can claim or is a check that was never watched failing.

## Re-verification at `1a03cdb`

The rerun started from the repository root at
`1a03cdbb32563f602740c0c38c9e795d0092e2f2` (tree
`2657653d810e86ec202b00b3afe17a25f9682c0e`) with a clean working tree.
`quality/rewrite/llama.py` is now
`00ade37db5b545c62c6166ed4c49a72321fb880f52b9d06bc2148f71cded5209`.
`quality/rewrite/test_llama.py` is unchanged (`78da3b4c…`). The binary is
still `885bc1e0…`.

| Command | Result |
| --- | --- |
| `python3 -I /tmp/records-audit/scripts/b1_caller.py -v` | `Ran 1 test … OK`. All five shapes and `candidates` report `computed_by` `evaluator`. No shape claims `candidate`, so the argv-subject check does not apply. The first invocation ended `FAILED (errors=1)` after 0.011 s. It overlapped a relink of `rewrite/target/debug/ceek` by another process (mtime 22:23:43, digest unchanged afterwards), and its traceback was not kept. Four later runs, one verbose and three plain, each showed `OK`. |
| `python3 -m unittest discover -s quality/rewrite -p test_llama.py` | `Ran 9 tests … OK` (row test unchanged) |
| `cargo xtask rewrite` | exit 0, last line `passed`. 203 Rust tests passed, 0 failed, 2 ignored. |

The other three row tests, the reproducer and the plants were not rerun at
`1a03cdb`. The director's commit touched none of their modules or tests, and
it changed only labels in `llama.py`.

## Revision and inputs

The audit ran from the repository root at
`cd918fa8c001bb2b436113bba04acace02dd2779` (tree
`cab53a4fc66594edc356590702294c41eea136ba`) with a clean working tree. The
four rows landed at `d3795f2dc5bf` (quic), `5d93b6ed5d97` (llama),
`06da9a3745b4` (congress) and `6a42198db204` (cityhall).

| File | SHA-256 |
| --- | --- |
| `quality/rewrite/quic.py` | `e15a60dcdefa81ecc49020225568ff758bd9f7d2e3776a0114eefbaadd23f77c` |
| `quality/rewrite/llama.py` | `ed8a339db5e79f7f855f175a8bceb65d382809119ccd5211aba19eb75413281a` |
| `quality/rewrite/congress.py` | `2204b9a6dbef211e87f30902b3984224a6246236d96f26a4230a4b66fb0009d8` |
| `quality/rewrite/cityhall.py` | `618b1e138a7caf9c7d82eda67af5dc2ff2608ff5c742ed718241716fcda1cc81` |
| `quality/rewrite/trials.py` | `765b4b41f0d8da90bb38d3a2c11df6da11054480ea82df8384431b36f42f73bf` (unchanged since the runners audit at `e012020`) |
| `quality/rewrite/test_quic.py` | `30045e5eea8f8c9e0913de853545e1f95990d3caa5887de05551e3f0b625310a` |
| `quality/rewrite/test_llama.py` | `78da3b4ca969196e3ab236ca4a52355a32f71555d2f929b156b809b44920f2b1` |
| `quality/rewrite/test_congress.py` | `ef02f4df08015fc81c3507858850075b4f41641d1bb6e89923473283655b6119` |
| `quality/rewrite/test_cityhall.py` | `5e49b42029e4003d3edd0260c12eeb8f64f35b5713a8a1d01f5877f417ed2b0c` |
| `rewrite/target/debug/ceek` (built by `cargo xtask rewrite`) | `885bc1e08c9add597c5cec985b01508231f198bc52df3800e398f985097aeaae` (the same digest the runners audit recorded) |

The scripts in the appendices were saved under `/tmp/records-audit/scripts/`
and run from the repository root with `python3 -I`. They import fixture
writers from the row tests themselves (`write_fixture`, `LlamaFixture`,
`_records`, `_discussions`), so every input is synthetic. Each scenario CLI
ran as its module docstring shows, `python3 quality/rewrite/<case>.py`. The
modules import `trials` from their own directory, so `-I` cannot be used
there.

## Commands run and what they showed

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 203 Rust tests passed, 0 failed, 2 ignored (the named live-model tests). |
| `python3 -m unittest discover -s quality/rewrite -p test_quic.py` | `Ran 4 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_llama.py` | `Ran 9 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_congress.py` | `Ran 5 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_cityhall.py` | `Ran 7 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite` | `Ran 159 tests … OK` |
| `python3 -I /tmp/records-audit/scripts/repro.py /tmp/records-audit/run1` (Appendix C, the integrated reproducer) | exit 0. Fifteen scenario CLI runs: four complete and eleven incomplete. See the next section. |
| `python3 -I /tmp/records-audit/scripts/plant.py /tmp/records-audit/plants2` (Appendix D) | 8 runs: one unplanted control (passed), 6 plants and one substitute-binary run. 4 plants made their row test fail. 2 plants and the `/bin/false` run left their tests passing (defects 1, 8 and 9). |
| `python3 -I /tmp/records-audit/scripts/b1_caller.py -v` (Appendix A) at `cd918fa` | `FAILED (failures=6)`: all five shapes and the candidate count report `computed_by` as `None`. |
| `python3 -I /tmp/records-audit/scripts/b1_fix.py /tmp/records-audit/b1fix` (Appendix B), then in that copy `python3 -m unittest discover -s quality/rewrite -p test_llama.py` and the Appendix A caller | `Ran 9 tests … OK`, then `Ran 1 test … OK`. The row test is unchanged. |
| `python3 -I /tmp/records-audit/scripts/llama_trial_refusal.py /tmp/records-audit/llama-trial` (Appendix E) | `TrialError: scenario failed: LlamaError`. The reason (`change 6127 is absent`) is lost (defect 5). |

## Complete against incomplete evidence

Every run below used the explicit scenario CLI with explicit input paths.
"Exit" is the CLI's exit code. Exit 2 is a named refusal on stderr.

### QUIC

| Variant | Exit | What the scenario reported |
| --- | --- | --- |
| complete fixture | 0 | `limited`: matched 93, returned 10, objection not in the page. `full`: 93, objection present, joined to the minutes, exact highlight. Decisions: the three Seoul decisions. The wrong date is `Contradicted`. Recordings, transcripts and the speech reader are `absent`. After the edit the journal is flagged. The restore clears it. |
| objection message removed | 0 | matched 92. `objection.hits` 0, `in_full` false, `joined_to_minutes` false. No absence claim is made. The zero is a count over the full selection, not a statement that nobody objected. |
| `Session date:` line removed from the minutes | 0 | `wrong_date` is `null`. **The wrong-date rejection control did not run, and nothing names that** (defect 2). |
| minutes document removed (chat only) | 0 | No decisions, `joined_to_minutes` false and `wrong_date` `null`. The redacted trial summary carries neither a minutes count nor a decision count, so the trial still records `complete` (defect 2). |

### llama.cpp

| Variant | Exit | What the scenario reported |
| --- | --- | --- |
| complete fixture, candidate wrapped to log its argv | 0 | `repeat_penalty`: documentation `1.1`, server member `penalty_repeat`, code `1.00`, `conflict` true. 17 queries, 2 candidates, audited mismatches `absent`. Shapes: `one_hop` Stated 1, `empty` NotSearched 0, `by_a_file` Stated 1, `files_of_an_issue` Stated 2, `openers` Stated 1. Full history `absent`, not claimed. **The candidate received 12 calls, all `build`, `ask`, `read`, `select` or `groups`. None of them names a shape subject (issue 101/102, `src/b.c`, `alice`)** (B1). |
| change 6127 removed | 2 | `llama: change 6127 is absent from discussions` |
| `server.cpp` removed | 2 | `llama: repeat_penalty has no server read` |
| sealed manifest claiming 1000/1000 over 2 questions and 3 documents | 0 | `full_history`: `sealed`, `claimed` true, documents 3, exact 1000, total 1000 (defect 4). |

### Congress

| Variant | Exit | What the scenario reported |
| --- | --- | --- |
| complete fixture, page size 2 | 0 | kinds speech 7 and trade 10. 3 trading members. Khanna speech `speech-k1`. 7 Khanna trades across the five issuers. Owner: 1 missing, 1 blank. Carter: 4 speeches, a limited page of 1, all listed terms zero, nearby `speech-c1` and `speech-c2`. |
| Khanna trade owners dropped | 0 | `owner_missing` 7, `owner_blank` 0. The absence is counted, never turned into a zero. |
| Carter speech added: "Drug prices are too high. Price gouging must end." | 0 | Carter has 5 speeches, **`all_terms_zero` true and `exact_hits` 0**. The nearby list is unchanged. Pinned ceek matches "whole words, case folded" (`crates/ceek-enrich/src/gather.rs:714`). There both listed terms hit this speech (defect 6). |
| changed expected digest | 2 | `prepared digest mismatch: expected 000…, got bbfe…`. No work directory was created. |

### City Hall

| Variant | Exit | What the scenario reported |
| --- | --- | --- |
| complete fixture | 0 | 9 feeds refreshed twice with the same pin, source IDs kept and no duplicates. Five joins match the independent file (hotel→legislation 42, hotel→agenda 42, Chamber→lobbying 45, Chamber→campaign 3, legislation→agenda 1). The update changes the pin, keeps IDs, and the old pin reopens. |
| `planning` feed file removed | 2 | `missing feed planning: source file`. No work directory was created. |
| `planning` feed file emptied | 2 | `candidate command build exited with code 1`. The refusal is correct but does not name the feed (defect 10). |
| one independent edge renamed, total unchanged | 2 | `independent join mismatch: hotel-contacts-legislation edges` |

## Expected answers stay out of the product

- `grep -rnIi -E "17,?967|4,?906|khanna|carter|repeat_penalty|penalty_repeat|6127|seoul|quic|llama|congress|cityhall|city hall|chamber|hotel|lobby|endian|ab7713fe|d0a6dfeb|72,?134"` over the 34 `src/*.rs` files in `rewrite/crates` returned nothing.
- In `quic.py`, `llama.py`, `congress.py` and `cityhall.py`, no non-comment
  line holds an answer count (93, 94, 110, 419, 137, 4906, 17967, 29, 13,
  60, 17, 1000, 72134, 186, 36 or 57). The only hits were timeouts (`60`)
  and the llama docstring.
- The scenario modules hold query parameters, not answers. Congress's
  member names, date, company terms, five issuers and Carter's terms match
  `tutorial/congress/questions.sh:27-45`. QUIC's search markers and field
  names come from the recipe the caller supplies.
- Answer-bearing inputs never reach the binary. City Hall's independent
  joins are read only by `_compare_join` (`cityhall.py:496`). Congress's
  expected digest is only compared (`congress.py:834`). The llama mismatch
  and sealed audits are read only in Python (`llama.py:1715`, `:1746`), and
  the llama argv log contains neither. For the first two this rests on
  reading the code. Only llama's argv was logged.

## Negative controls

Each plant extracted `quality/rewrite` and `tutorial/llama` at `HEAD` into
its own directory, applied one exact replacement and ran the row test there
against the same binary (Appendix D).

| Plant | Row test | Reading |
| --- | --- | --- |
| none (control) | `test_quic.py` OK | The disposable copy reproduces. |
| quic: the limited view asks for 10000 | FAILED (2): `93 != 10` | caught |
| quic: the objection search marker changed | FAILED (2) | caught |
| llama: full history is claimed with no sealed audit | FAILED (1 failure, 1 error): `'sealed' != 'absent'` | caught |
| llama: `CEEK_LLAMA_BINARY=/bin/false` for the shape test | **OK** | The shape test never runs the candidate (B1). |
| congress: only the first group page is read | FAILED (setUpClass): `issuer NVIDIA totals disagree across views` | caught |
| cityhall: the edge-for-edge comparison is removed | **OK** | Never watched failing (defect 8). Appendix C shows the unplanted check refusing a renamed edge. |
| cityhall: the repeated-refresh guard is removed | **OK** | Never watched failing (defect 9). |

## Defects

### Blocking — routed to the director, closed at `1a03cdb`

**1 (B1). The llama shapes and query candidates are the evaluator's, not the
candidate's.** `measure` gets the five shapes from `query_shape`
(`llama.py:1735-1737`) and the candidate rows from `extract_records` and
`evaluate_query` (`llama.py:1707-1714`). Both are Python reimplementations
of the old engine's enrichment and typed queries. The only candidate calls
are the repeat_penalty trace (`build`, `ask`, `read`), one `ask` for
coverage, a `select` for change 6127 and one `groups`. The summary puts
`discussions.shapes` (with `Stated`/`NotSearched` statuses) and
`manual.candidates` beside product results, and nothing marks who computed
them. Under rule 4 this is a silent substitution. The case asks the
product to "exercise all five issue, file and author query shapes offline"
and to "preserve 17 queries, 60 candidates". This runner cannot show that.

- **Failing caller:** Appendix A (6 failures at `cd918fa`).
- **Smallest correction (Appendix B, 4 lines in `llama.py`):** add
  `"computed_by": "evaluator"` to each shape result and to `candidates`, and
  keep it in the redacted summary. The unchanged row test and the caller
  both pass in the corrected copy. This makes the gap visible. It does not
  close it.
- **Decision for the director:** either accept the label, so the llama
  receipt must record shapes and candidates as "could not judge" for the
  product, or order a repair that answers the shapes through candidate
  commands. One way would be one prepared document per `closes`/`touches`
  edge, answered with `select` and `join`. That would set
  `computed_by: "candidate"`, and the caller's argv check would then
  apply. Changing `llama.py` is outside this row.
- **Director decision (2026-12-22): both.** The director applied the
  Appendix B label in `llama.py`, with its docstring, so the substitution is
  no longer silent. Until a repair lands, the llama shapes and candidates
  count as "could not judge" for the product. That label is not case
  credit: `case.llama` requires the product to exercise the five shapes and
  preserve the 17 queries' candidates. So the director also ordered row
  `llama-candidate` (shapes and candidates through candidate commands, plus
  defects 4 and 5) and its audit `REVIEW-audit-llama`. `route.py` allows at
  most four implementation rows per audited batch, and every open batch was
  full, so the pair sits right after this row. `sep`, `mail`, `clients` and
  `research` now depend on `REVIEW-audit-llama`.
- **Closed at `1a03cdb` as a silent substitution.** The Appendix A caller
  passes and the unchanged row test passes. The open part is the product
  gap: the candidate computes neither the five shapes nor the 17 queries'
  candidate rows. It moves to `llama-candidate`, together with defects 4
  and 5, and `REVIEW-audit-llama` audits that repair. Neither this row nor a
  receipt may count an `evaluator` result as the candidate's. The Appendix D
  `/bin/false` plant stays the check for the repair. While the shapes are
  computed in Python, the shape test passes without a candidate.

### Non-blocking

2. **QUIC: missing minutes or a missing session date complete without
   naming the skipped control.** Owner: quic. With no `record.date` claim,
   `wrong_date` stays `None` (`quic.py:503-537`) and the run exits 0. The
   redacted summary (`quic.py:912-986`) has no minutes or decision count.
   With the minutes removed, a trial still records `complete` with
   `wrong_date_support: null`. Correction: refuse when no minutes or no
   single-valued date claim is available, and put the minutes and decision
   counts in the summary.
3. **QUIC: `_verify_claims` zips statements and results without comparing
   their lengths** (`quic.py:268-274`). Owner: quic. The row test checks the
   length (`test_quic.py:427`). A trial would not. Nit.
4. **llama: a sealed full-history claim is self-declared.** Owner: llama.
   `full_history_claim` checks the digests and the source line count. It
   copies `exact` and `total` from the manifest without relating them to
   the questions or key files, and it does not compare `documents` with the
   registered 72,134. Appendix C reports `claimed: true` with 1000/1000 over
   2 questions and 3 documents. Until this is fixed, `REVIEW-cert-records`
   must check the population and recount the result itself. Repair ordered
   in `llama-candidate`.
5. **llama: refusals lose their reason under `trials.py`.** Owner:
   `llama-candidate`.
   `LlamaError` derives from `Exception` (`llama.py:71`), so `trials.py:687`
   reports only `scenario failed: LlamaError` (Appendix E). Correction:
   derive it from `TrialError`, as the other three runners do.
6. **Congress: the term search is narrower than pinned ceek's, and the
   summary does not say so.** Owners: congress (disclosure) and the director
   (product capability). `select --contains` is a case-sensitive literal
   substring. Pinned ceek matches whole words, case folded, with trailing
   `*` prefixes. A capitalised "Drug prices" or "Price gouging" stays at
   zero (see the table above). Substring stems such as `lower` also match
   inside other words, so nearby counts can differ from pinned ceek's. The
   reject line says the search "says nothing about untested wording", so
   the summary must name the match mode it tested.
7. **Congress: the summary does not record whether the digest it compared
   was the registered pin.** Owner: congress. An `expected-sha256` asset
   overrides the registry (`congress.py:880-883`). The redacted `prepared`
   block (`congress.py:710-713`) gives `sha256` and `matches` only. A
   reviewer can compare `sha256` by hand. A `registered` flag would make
   this explicit.
8. **City Hall: the edge-for-edge comparison was never watched failing.**
   Owner: cityhall. `test_independent_join_mismatch_refused` drops an edge
   and lowers `total`, so the `total` check fires first
   (`test_cityhall.py:706-727`). Removing `cityhall.py:524-525` leaves all 7
   tests passing. Correction: a test that renames one edge and keeps the
   total, like Appendix C's `independent_edge_swapped_same_total`.
9. **City Hall: the repeated-refresh guard was never watched failing.**
   Owner: cityhall. Removing `cityhall.py:716-718` leaves all 7 tests
   passing, because the real binary never changes its pin on a rerun. A fake
   candidate that returns a new pin on the second build would show this
   guard failing.
10. **City Hall: an empty feed is refused without naming the feed.** Owner:
    cityhall. The message is `candidate command build exited with code 1`.
    Nit.

## Boundaries

- **The fixtures are small and synthetic.** Nothing here ran at the
  declared scale: 93 messages and the Seoul mail, 72,134 llama documents,
  the 17,967-trade prepared file, the dated nine City Hall feeds. The real
  counts belong to `REVIEW-cert-records` under `HUMAN-data`.
- **Python derives values from product output.** For example
  `objection_in_limited`, delays and `all_terms_zero` are evaluation of
  product outputs and stay outside the product. B1 is a different thing:
  there Python produces the result itself.
- **The product check is lexical.** The grep shows that no answer string or
  domain name is in the product source. It cannot rule out an answer
  encoded indirectly.
- The `trials.py` boundaries in `rewrite/audits/runners.md` still apply.
  Grants are local files, the supervisor store is trusted, and only
  `wall_s` is enforced unless a scenario charges.

## Not done in this audit

- No real or private corpus, sealed row-42 audit, City Hall consumer or
  registered prepared file was used. None is available to a worker.
- `node --test rewrite/ui/test.mjs` was not run. No UI file is in scope.
- This row repaired none of defects 1–10, and it may change only this file.
  The director applied the defect-1 label at `1a03cdb`. The defect-1
  product gap and defects 4–5 belong to `llama-candidate`.

## Line delta

Source: 0 lines. Tests: 0 lines. Only this file changed. The commit body
records its line count. The appendices are the scripts that were run,
reproduced verbatim.

## Appendix A — B1 failing caller (`/tmp/records-audit/scripts/b1_caller.py`)

```python
"""B1 failing caller. Run from the repository root:
    python3 -I /tmp/records-audit/scripts/b1_caller.py -v

A llama result must say who computed each field-only shape and the query
candidate counts.  A result computed by the candidate must be backed by a
candidate command that names that shape's subject.
"""

import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / "quality/rewrite"))
import test_llama  # noqa: E402
from llama import SHAPES, measure  # noqa: E402

BIN = Path(__import__("os").environ.get("CEEK_LLAMA_BINARY", ROOT / "rewrite/target/debug/ceek"))


class B1(unittest.TestCase):
    def test_shapes_and_candidates_name_who_computed_them(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp = Path(tmp)
            log = tmp / "argv.log"
            wrapper = tmp / "ceek"
            wrapper.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\nexec "{BIN}" "$@"\n')
            wrapper.chmod(0o755)
            f = test_llama.LlamaFixture(tmp / "in")
            result = measure(
                wrapper, manual=f.manual, discussions=f.discussions,
                recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
                workdir=tmp / "work", shape_subjects=test_llama.SUBJECTS,
            )
            calls = log.read_text().splitlines()
            for shape in SHAPES:
                entry = result["discussions"]["shapes"][shape]
                with self.subTest(shape=shape):
                    self.assertIn(entry.get("computed_by"), {"candidate", "evaluator"})
                    if entry["computed_by"] == "candidate":
                        subject = str(next(iter(test_llama.SUBJECTS[shape].values())))
                        self.assertTrue(any(subject in call for call in calls))
            self.assertIn(
                result["manual"]["candidates"].get("computed_by"), {"candidate", "evaluator"}
            )


if __name__ == "__main__":
    unittest.main()
```

## Appendix B — smallest correction, tested in a copy

`/tmp/records-audit/scripts/b1_fix.py` applies these four insertions to a
`git archive HEAD` copy. The row test and Appendix A then pass in that copy,
run through `/tmp/records-audit/scripts/run_in.py` (Appendix E).

```diff
@@ -535,6 +535,7 @@ def _relation_result(
         "rows": rows,
         "count": len(rows),
         "status": "Stated" if rows else "NotSearched",
+        "computed_by": "evaluator",
         "coverage": {
             "reader": None,
             "scope": "GitHub's own issue, change, author and file fields",
@@ -1762,6 +1763,7 @@ def measure(
                 "names": sorted(loaded_queries),
             },
             "candidates": {
+                "computed_by": "evaluator",
                 "count": candidate_total,
                 "per_query": per_query,
                 "rows": query_rows,
@@ -1835,6 +1837,7 @@ def _compact_shape(result: dict) -> dict:
         "rows": [dict(row) for row in result["rows"]],
         "count": result["count"],
         "status": result["status"],
+        "computed_by": result["computed_by"],
         "coverage": {
             "reader": coverage["reader"],
             "scope": coverage["scope"],
@@ -1894,6 +1897,7 @@ def _summary_from_result(result: dict) -> dict:
                 "names": list(manual["queries"]["names"]),
             },
             "candidates": {
+                "computed_by": manual["candidates"]["computed_by"],
                 "count": manual["candidates"]["count"],
                 "per_query": dict(manual["candidates"]["per_query"]),
             },
```

The llama docstring and `tutorial/llama` text should say the same thing in
the same commit, by rule 6.

## Appendix C — integrated reproducer (`/tmp/records-audit/scripts/repro.py`)

```python
"""Integrated reproducer for REVIEW-audit-records.

Run from the repository root:  python3 -I /tmp/records-audit/scripts/repro.py OUT
OUT must not exist.  Fixtures come from the four row tests' own writers.
Each scenario is driven through its explicit CLI (python3 quality/rewrite/<x>.py)
on a complete fixture and on incomplete variants.  Prints one JSON object.
"""

import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path.cwd()
QR = ROOT / "quality/rewrite"
sys.path.insert(0, str(QR))
import test_cityhall  # noqa: E402
import test_congress  # noqa: E402
import test_llama  # noqa: E402
import test_quic  # noqa: E402

BIN = ROOT / "rewrite/target/debug/ceek"
OUT = Path(sys.argv[1])
OUT.mkdir()
LOG = OUT / "argv.log"
report = {"binary_sha256": hashlib.sha256(BIN.read_bytes()).hexdigest()}


def cli(module, *args, env=None):
    proc = subprocess.run(
        ["python3", str(QR / f"{module}.py"), *[str(a) for a in args]],
        cwd=ROOT,
        capture_output=True,
        text=True,
        env=env,
    )
    body = json.loads(proc.stdout) if proc.returncode == 0 else None
    return proc.returncode, body, proc.stderr.strip().splitlines()[-1:] or [""]


# ---------------------------------------------------------------- quic
def quic(name, mail=None, notes=None):
    d = OUT / f"quic-{name}"
    paths = test_quic.write_fixture(d / "in")
    if mail is not None:
        test_quic._write_jsonl(paths["mail"], mail(test_quic._mail_records()))
        test_quic._write_jsonl(paths["mail-edited"], mail(test_quic._mail_records(edited=True)))
    if notes is not None:
        test_quic._write_jsonl(paths["notes"], notes(test_quic._notes_records()))
    code, obs, err = cli(
        "quic", "run", "--binary", BIN, "--mail", paths["mail"],
        "--mail-edited", paths["mail-edited"], "--notes", paths["notes"],
        "--mail-recipe", paths["mail-recipe"], "--notes-recipe", paths["notes-recipe"],
        "--work", d / "work",
    )
    if obs is None:
        return {"exit": code, "stderr": err}
    return {
        "exit": code,
        "limited": {k: obs["limited"][k] for k in ("matched", "returned", "objection_in_limited")},
        "full_total": obs["full"]["total"],
        "objection": {k: obs["objection"].get(k) for k in ("hits", "in_full", "joined_to_minutes", "highlight_ok")},
        "decisions": sorted(c["value"] for c in obs["claims"]["notes"] if c["field"] == "record.decision"),
        "wrong_date": obs["wrong_date"] and obs["wrong_date"]["support"],
        "media": {k: obs["media"][k] for k in ("recordings", "transcripts", "speech_reader")},
        "journal_flagged": obs["edit"]["journal"]["flagged"],
        "restore_cleared": obs["edit"]["restore"]["cleared"],
    }


def no_objection(records):
    return [r for r in records if r["id"] != "mail-093"]


def no_session_date(records):
    out = []
    for r in records:
        r = dict(r)
        r["content"] = "\n".join(l for l in r["content"].split("\n") if not l.startswith("Session date:"))
        out.append(r)
    return out


report["quic"] = {
    "complete": quic("complete"),
    "objection_removed": quic("no-objection", mail=no_objection),
    "session_date_removed": quic("no-date", notes=no_session_date),
    "minutes_removed": quic("no-minutes", notes=lambda rs: [r for r in rs if r["kind"] != "minutes"]),
}

# ---------------------------------------------------------------- llama
RECIPE = ROOT / "tutorial/llama/llama-cpp-findings.recipe.toml"
QUERIES = ROOT / "tutorial/llama/queries"
wrapper = OUT / "logged-ceek"
wrapper.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{LOG}"\nexec "{BIN}" "$@"\n')
wrapper.chmod(0o755)


def llama(name, binary=BIN, discussions=None, manual=None, sealed=None):
    d = OUT / f"llama-{name}"
    f = test_llama.LlamaFixture(d / "in")
    if discussions is not None:
        test_llama._write_json(f.discussions, discussions(test_llama._discussions()))
    if manual is not None:
        test_llama._write_jsonl(f.manual, manual(test_llama._manual_records()))
    args = ["measure", "--binary", binary, "--manual", f.manual, "--discussions", f.discussions,
            "--recipe", RECIPE, "--queries", QUERIES, "--workdir", d / "work", "--subjects", f.subjects]
    if sealed is not None:
        args += ["--sealed-audit", sealed(d)]
    code, obs, err = cli("llama", *args)
    if obs is None:
        return {"exit": code, "stderr": err}
    shapes = obs["discussions"]["shapes"]
    return {
        "exit": code,
        "repeat_penalty": {
            "doc": obs["manual"]["repeat_penalty"]["documentation"]["value"],
            "member": obs["manual"]["repeat_penalty"]["server"]["member"],
            "code": obs["manual"]["repeat_penalty"]["source"]["value"],
            "conflict": obs["manual"]["repeat_penalty"]["conflict"],
        },
        "queries": obs["manual"]["queries"]["count"],
        "candidates": obs["manual"]["candidates"]["count"],
        "audited_mismatches": obs["manual"]["audited_mismatches"]["status"],
        "shapes": {s: [shapes[s]["status"], shapes[s]["count"]] for s in shapes},
        "field_only_coverage": obs["discussions"]["field_only_coverage"]["status"],
        "full_history": {k: obs["full_history"].get(k) for k in ("status", "claimed", "documents", "exact", "total")},
    }


def inflated_seal(d):
    s = d / "sealed"
    s.mkdir()
    q = test_llama._write_jsonl(s / "q.jsonl", [{"id": "q1"}, {"id": "q2"}])
    k = test_llama._write_jsonl(s / "k.jsonl", [{"id": "q1"}, {"id": "q2"}])
    src = test_llama._write_jsonl(s / "src.jsonl", [{"id": "d1"}, {"id": "d2"}, {"id": "d3"}])
    sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
    return test_llama._write_json(s / "audit.json", {
        "sealed": True, "documents": 3,
        "questions": {"path": q.name, "sha256": sha(q)},
        "key": {"path": k.name, "sha256": sha(k)},
        "source": {"path": src.name, "sha256": sha(src), "documents": 3},
        "result": {"exact": 1000, "total": 1000},
    })


report["llama"] = {
    "complete_logged": llama("complete", binary=wrapper),
    "candidate_subcommands": sorted({line.split()[2] for line in LOG.read_text().splitlines()}),
    "candidate_calls": len(LOG.read_text().splitlines()),
    "change_6127_removed": llama(
        "no-6127", discussions=lambda d: dict(d, changes=[c for c in d["changes"] if c["number"] != 6127])),
    "server_removed": llama(
        "no-server", manual=lambda rs: [r for r in rs if "server.cpp" not in r["id"]]),
    "sealed_1000_of_2_questions_3_docs": llama("inflated-seal", sealed=inflated_seal),
}

# ---------------------------------------------------------------- congress
def congress(name, records=None, digest=None):
    d = OUT / f"congress-{name}"
    paths = test_congress.write_fixture(d / "in")
    if records is not None:
        test_congress._write_jsonl(paths["prepared"], records(test_congress._records()))
    real = hashlib.sha256(paths["prepared"].read_bytes()).hexdigest()
    code, obs, err = cli(
        "congress", "run", "--binary", BIN, "--prepared", paths["prepared"],
        "--recipe", paths["recipe"], "--expected-sha256", digest or real,
        "--page-size", "2", "--work", d / "work",
    )
    if obs is None:
        return {"exit": code, "stderr": err, "work_exists": (d / "work").exists()}
    t = obs["khanna_trades"]
    c = obs["carter"]
    return {
        "exit": code,
        "kinds": obs["kind_groups"]["counts"],
        "trading_members": obs["trading_members"]["total_groups"],
        "khanna_speech": obs["khanna_speech"]["ids"],
        "khanna_trades": t["total"], "issuers": t["issuer_totals"],
        "owner_missing": t["owner_missing"], "owner_blank": t["owner_blank"],
        "carter_full": c["full"]["total"], "carter_limited_returned": c["limited"]["returned"],
        "carter_all_terms_zero": c["all_terms_zero"],
        "carter_exact_hits": sum(i["total"] for i in c["term_hits"]),
        "nearby": [n["document"] for n in c["nearby"]],
        "missing_values": obs["missing_values"],
    }


def capitalised_carter(records):
    return records + [test_congress._speech(
        "speech-c5", member_id="C001", common_name="Buddy Carter", date="2025-05-05",
        title="SENIORS", content="Drug prices are too high. Price gouging must end.")]


def owners_dropped(records):
    out = []
    for r in records:
        r = dict(r)
        if r.get("common_name") == "Ro Khanna" and r["kind"] == "trade":
            r.pop("owner", None)
        out.append(r)
    return out


report["congress"] = {
    "complete": congress("complete"),
    "capitalised_carter_terms": congress("capitalised", records=capitalised_carter),
    "owners_dropped": congress("no-owners", records=owners_dropped),
    "changed_digest": congress("changed-digest", digest="0" * 64),
}

# ---------------------------------------------------------------- cityhall
def cityhall(name, mutate=None):
    d = OUT / f"cityhall-{name}"
    fx = test_cityhall.write_fixture(d / "in")
    independent = fx["independent"]
    if mutate is not None:
        independent = mutate(fx, d) or independent
    code, obs, err = cli(
        "cityhall", "run", "--binary", BIN, "--contract", fx["contract"],
        "--independent-joins", independent, "--work", d / "work",
    )
    if obs is None:
        return {"exit": code, "stderr": err, "work_exists": (d / "work").exists()}
    return {
        "exit": code,
        "feeds": len(obs["contract"]["feeds"]),
        "refresh": obs["refresh"],
        "joins": {n: [j["total"], j["left_missing"], j["right_missing"]] for n, j in obs["joins"].items()},
        "update": obs["update"] and {k: obs["update"][k] for k in ("all_pin_changed", "all_ids_preserved", "all_old_pins_readable")},
    }


def empty_feed(fx, d):
    fx["sources"]["planning"].write_text("")


def drop_feed(fx, d):
    fx["sources"]["planning"].unlink()


def swap_edge(fx, d):
    ind = json.loads(fx["independent"].read_text())
    join = ind["joins"]["hotel-contacts-legislation"]
    left, right = join["edges"][0]["left"], join["edges"][0]["right"]
    join["edges"][0] = {"left": left, "right": right + "-other"}
    path = d / "independent-swapped.json"
    path.write_text(json.dumps(ind))
    return path


report["cityhall"] = {
    "complete": cityhall("complete"),
    "feed_file_removed": cityhall("no-feed", drop_feed),
    "feed_file_empty": cityhall("empty-feed", empty_feed),
    "independent_edge_swapped_same_total": cityhall("swapped", swap_edge),
}

print(json.dumps(report, indent=1, sort_keys=True))
```

## Appendix D — planted controls (`/tmp/records-audit/scripts/plant.py`)

```python
"""Planted negative controls for REVIEW-audit-records.

Run from the repository root:  python3 -I /tmp/records-audit/scripts/plant.py OUT
Each plant extracts quality/rewrite and tutorial/llama at HEAD (git archive)
into OUT/<plant>, applies one exact replacement (count must be 1), points the
row test at the already built binary through its CEEK_*_BINARY variable and
runs the named test module or test.  Prints one line per plant.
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
ENV = dict(os.environ, CEEK_QUIC_BINARY=str(BIN), CEEK_LLAMA_BINARY=str(BIN),
           CEEK_CONGRESS_BINARY=str(BIN), CEEK_CITYHALL_BINARY=str(BIN))

PLANTS = [
    # name, file, old, new, unittest target, env override
    ("control-none", None, None, None, ["discover", "-s", "quality/rewrite", "-p", "test_quic.py"], {}),
    ("quic-limited-view-is-full", "quic.py",
     '            "--limit",\n            "10",\n', '            "--limit",\n            "10000",\n',
     ["discover", "-s", "quality/rewrite", "-p", "test_quic.py"], {}),
    ("quic-objection-search-dropped", "quic.py",
     '"Objection:"', '"No-such-marker:"',
     ["discover", "-s", "quality/rewrite", "-p", "test_quic.py"], {}),
    ("llama-full-history-claimed-without-seal", "llama.py",
     '        full_history = {\n            "status": "absent",\n            "claimed": False,',
     '        full_history = {\n            "status": "sealed",\n            "claimed": True,',
     ["discover", "-s", "quality/rewrite", "-p", "test_llama.py"], {}),
    ("llama-shapes-with-no-candidate", None, None, None,
     ["test_llama.LlamaTests.test_author_and_file_queries_all_five_shapes"],
     {"CEEK_LLAMA_BINARY": "/bin/false"}),
    ("congress-first-group-page-only", "congress.py",
     '        if offset >= total_groups:\n            break\n'
     '    if len(counts) != total_groups:\n'
     '        raise CongressError("group pages did not cover every total_groups entry")\n'
     '    if sum(counts.values()) + missing != matched:\n'
     '        raise CongressError("group counts and missing do not sum to matched")\n',
     '        break\n',
     ["discover", "-s", "quality/rewrite", "-p", "test_congress.py"], {}),
    ("cityhall-edge-comparison-removed", "cityhall.py",
     '    if sorted(actual) != expected["edges"]:\n'
     '        raise CityhallError(f"independent join mismatch: {name} edges")\n',
     '    pass\n',
     ["discover", "-s", "quality/rewrite", "-p", "test_cityhall.py"], {}),
    ("cityhall-repeat-refresh-check-removed", "cityhall.py",
     '        if not same_pin:\n'
     '            raise CityhallError(f"feed {name} repeated refresh changed the snapshot")\n',
     '        same_pin = True\n',
     ["discover", "-s", "quality/rewrite", "-p", "test_cityhall.py"], {}),
]

archive = subprocess.run(["git", "archive", "HEAD", "quality/rewrite", "tutorial/llama"],
                         cwd=ROOT, capture_output=True, check=True).stdout
for name, file, old, new, target, extra in PLANTS:
    copy = OUT / name
    copy.mkdir()
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(copy, filter="data")
    if file is not None:
        path = copy / "quality/rewrite" / file
        text = path.read_text(encoding="utf-8")
        if text.count(old) != 1:
            print(f"{name}: PLANT NOT APPLIED (matches={text.count(old)})")
            continue
        path.write_text(text.replace(old, new), encoding="utf-8")
    cwd = copy if target[0] == "discover" else copy / "quality/rewrite"
    proc = subprocess.run([sys.executable, "-m", "unittest", *target], cwd=cwd,
                          capture_output=True, text=True, env=dict(ENV, **extra))
    last = [l for l in proc.stderr.splitlines()
            if l.startswith(("OK", "FAILED", "Ran ")) or "Error:" in l or l.startswith("ERROR:")]
    print(f"{name}: exit {proc.returncode} {' | '.join(last)}")
```

Output at `cd918fa`:

```text
control-none: exit 0 Ran 4 tests in 1.651s | OK
quic-limited-view-is-full: exit 1 AssertionError: 93 != 10 | AssertionError: 93 != 10 | Ran 4 tests in 0.999s | FAILED (failures=2)
quic-objection-search-dropped: exit 1 AssertionError: False is not true | AssertionError: False is not true | Ran 4 tests in 1.981s | FAILED (failures=2)
llama-full-history-claimed-without-seal: exit 1 ERROR: test_runnable_case_through_trials_positive_and_rejection (test_llama.LlamaTests.test_runnable_case_through_trials_positive_and_rejection) | trials.TrialError: scenario failed: KeyError | AssertionError: 'sealed' != 'absent' | Ran 9 tests in 0.988s | FAILED (failures=1, errors=1)
llama-shapes-with-no-candidate: exit 0 Ran 1 test in 0.001s | OK
congress-first-group-page-only: exit 1 ERROR: setUpClass (test_congress.CongressWorkflowTests) | congress.CongressError: issuer NVIDIA totals disagree across views | Ran 0 tests in 0.157s | FAILED (errors=1)
cityhall-edge-comparison-removed: exit 0 Ran 7 tests in 3.763s | OK
cityhall-repeat-refresh-check-removed: exit 0 Ran 7 tests in 4.269s | OK
```

## Appendix E — helpers

`/tmp/records-audit/scripts/llama_trial_refusal.py`:

```python
"""Run from the repository root: python3 -I /tmp/records-audit/scripts/llama_trial_refusal.py OUT
Shows how a llama refusal (change 6127 absent) is reported through trials.run."""

import sys
from pathlib import Path

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / "quality/rewrite"))
import test_llama  # noqa: E402
from llama import write_case  # noqa: E402
from trials import TrialError, run  # noqa: E402

out = Path(sys.argv[1])
out.mkdir()
f = test_llama.LlamaFixture(out / "in")
data = test_llama._discussions()
data["changes"] = [c for c in data["changes"] if c["number"] != 6127]
test_llama._write_json(f.discussions, data)
files = write_case(
    out / "case", candidate_binary=ROOT / "rewrite/target/debug/ceek",
    candidate_revision="2" * 40, manual=f.manual, discussions=f.discussions,
    recipe=test_llama.RECIPE, queries=test_llama.QUERIES, subjects=f.subjects,
    ceilings=test_llama.CEILINGS,
)
try:
    run(files["candidate"], files["case"], files["assets"], files["grant"],
        out / "trial-out", ceilings=test_llama.CEILINGS)
    print("completed")
except TrialError as error:
    print(f"TrialError: {error}")
```

`/tmp/records-audit/scripts/run_in.py` (runs a command in a disposable copy
with the four `CEEK_*_BINARY` variables set to the lane's binary; the
binary path is the lane's `rewrite/target/debug/ceek`):

```python
import os
import subprocess
import sys
from pathlib import Path

BIN = "<lane>/rewrite/target/debug/ceek"
env = dict(os.environ, CEEK_QUIC_BINARY=BIN, CEEK_LLAMA_BINARY=BIN,
           CEEK_CONGRESS_BINARY=BIN, CEEK_CITYHALL_BINARY=BIN)
proc = subprocess.run(sys.argv[2:], cwd=Path(sys.argv[1]), env=env,
                      capture_output=True, text=True)
lines = (proc.stdout + proc.stderr).splitlines()
print("\n".join(l for l in lines if l.startswith(("Ran ", "OK", "FAILED", "FAIL:", "ERROR:", "AssertionError"))))
print("exit", proc.returncode)
```

`/tmp/records-audit/scripts/b1_fix.py` performs the four exact replacements
shown in Appendix B on a `git archive HEAD quality/rewrite tutorial/llama`
copy. It refuses unless each replacement matches exactly once.
