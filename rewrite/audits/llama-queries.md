# Audit of the llama query repair

Row `REVIEW-audit-llama-queries`. This audit checks the three repair rows,
`claims-read` (`6e4692546e60`), `claims-query` (`090d530827b0`) and
`llama-queries` (`296a050a79ba`). It checks them against B2 and defects 2
and 4 of [`llama.md`](llama.md). It logs every candidate command and checks
that the 17 queries' rows labelled `computed_by: "candidate"` depend on
candidate commands, not on Python's reading. It reruns `llama.md`'s Appendix
D caller and both relabel plants, the three row tests and `cargo xtask
rewrite`. It plants negative controls in disposable copies and drives one
integrated reproducer through `trials.run` and the public CLI. **This audit
gives no case credit.** No model, judge, network, private corpus or
registered input was used. Only this file was changed.

**Verdict: passed at `355859f`. B2 and defects 2 and 4 are closed on the
synthetic fixture. No blocker remains, so `sep`, `mail`, `clients` and
`research` may start.** Five new non-blocking defects are routed below
(9–13). Defect 9 needs a director decision before `REVIEW-cert-records`: the
public query command answers one tracked query file wrongly when it is given
the file as it stands.

| `llama.md` defect | Status at `355859f` |
| --- | --- |
| 1 (B2), the 17 queries' rows are the evaluator's reading | **Closed.** The candidate builds the manual with the findings recipe's translated rules (12 claim types with 41 rules, and 6 entity types). It answers each query with one logged `ask --query … --at PIN`. No `extract_records`, `evaluate_query` or `_compare` call runs inside `measure`. Four Python-side changes leave all 17 counts and every row unchanged. Three wrongly answering candidates change them (Appendix B). |
| 2, the row test cannot tell candidate rows from relabelled evaluator rows | **Closed.** Both relabel plants now fail the row test. The query plant is caught by `test_candidate_queries_follow_candidate_not_python_reading`. The shape plant is caught by `test_shapes_depend_on_candidate_answers`. |
| 4, a truncated selection is not refused | **Closed.** `select`, `groups`, `ask --query` and the two direct pages (change 6127, kind groups) compare the returned length with the reported total. Each refuses by name (`llama.py:1320`, `:1352`, `:1823`, `:2414`, `:2436`). `LIMIT = 1` gives `candidate select page is truncated: returned 1 of 2 …`. Removing any one of the five checks fails the row test. |
| 8, nothing turns `evaluator` into could not judge | **Moot for the queries.** The label is `candidate` again, and now it is earned. |
| 3, 5, 6, 7 | Unchanged (Appendix C rerun). Not owned by these rows. |

## Revision and inputs

The audit ran from the repository root at
`355859fe17af34639e5f9550e10db1255c586688` (tree
`0a364f68a551f548d244d93f1d4cc9ad4a7b9c17`) with a clean working tree.
Since the earlier audit's `41c775a`, the three repair commits changed
`rewrite/crates/ceek-corpus/src/{claims,layers,lib,recipe}.rs`,
`rewrite/crates/ceek-records/src/{lib,query}.rs`,
`rewrite/crates/ceek/src/{api,main}.rs`,
`rewrite/crates/ceek/tests/{claims,query}.rs`, `quality/rewrite/llama.py` and
`quality/rewrite/test_llama.py`. The rest of the diff is queue marks and the
earlier audit. Scripts were saved under `/tmp/llq-audit/scripts/` and run from
the repository root with `python3 -I`. Every input comes from `test_llama.py`'s
own writers and the tracked `tutorial/llama` recipe and queries.

| File | SHA-256 at `355859f` |
| --- | --- |
| `quality/rewrite/llama.py` | `e0c2a9d6ec37336f722858d4b5ba4dfdf262e6c692d8d305aa2a32264e02e551` |
| `quality/rewrite/test_llama.py` | `3f9b16d8a7277dd333a46d68f71ad656189d3722e8a0c1af57ab2e5173dfc51d` |
| `quality/rewrite/trials.py` | `765b4b41f0d8da90bb38d3a2c11df6da11054480ea82df8384431b36f42f73bf` (unchanged) |
| `rewrite/target/debug/ceek` (rebuilt by `cargo xtask rewrite`) | `e774249d57caee14118f3fabec0f7b7739189a25f7e98d5db29097ee7a21a2db` |
| `/tmp/llama-audit/scripts/b2_caller.py` (`llama.md` Appendix D) | `54d6e5b4e7083d633e7679410fda31310eef1173b5271315d0b025ebbb189a88` (as recorded) |
| `/tmp/llq-audit/scripts/boundary2.py` (Appendix A) | `a06b6ca4bdfa0e3c0db8a2ea49c06b1a2755ccac5b394af896979fbe9e2549a9` |
| `/tmp/llq-audit/scripts/dependence.py` (Appendix B) | `88960d28672459d2afe71aafd7be54629ce0106e03eed5bc049c642a25ab7184` |
| `/tmp/llq-audit/scripts/plant2.py` (Appendix C) | `6eadf5a7a324aeadc7de54f9514db79281c3c1de0f2913eeb2dcc107ef98a32c` |
| `/tmp/llq-audit/scripts/repro2.py` (Appendix D) | `e081c5f583032c3e800220cae06c7ad016b983dba10334bff4d25f82dbc44c14` |

## Commands run and what they showed

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 215 Rust tests passed, 0 failed, 2 ignored (the named live-model tests). |
| `cargo test --locked -p ceek --test claims` (from `rewrite/`, `claims-read`'s row test) | 5 passed |
| `cargo test --locked -p ceek --test query` (from `rewrite/`, `claims-query`'s row test) | 7 passed |
| `python3 -m unittest discover -s quality/rewrite -p test_llama.py` (`llama-queries`'s row test) | `Ran 14 tests … OK` |
| `python3 -m unittest discover -s quality/rewrite` | `Ran 164 tests … OK` |
| `cargo check --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (from `rewrite/`) | finished, no error. The new `ceek-records::query` is `no_std` with alloc. |
| `python3 -I /tmp/llama-audit/scripts/b2_caller.py -v` (`llama.md` Appendix D) | `Ran 1 test … OK`. At `41c775a` it passed only because the label was `evaluator`. Now the label is `candidate`, so its assertion runs and holds: `per_query` is unchanged when `extract_records` drops `code_default`. |
| `python3 -I /tmp/llama-reaudit/scripts/label_plant.py /tmp/llq-audit/label` (`llama.md` Appendix F) | Step 1: before `{"computed_by": "candidate", "count": 2}`, after the Python-only reading change also `{"computed_by": "candidate", "count": 2}`, with the same nonzero queries. Step 2 prints `PLANT NOT APPLIED (matches=0)`: the label it reverts is already `candidate`. The new label control is in Appendix C. |
| `python3 -I /tmp/llama-audit/scripts/b1_caller.py -v` (records Appendix A) | `Ran 1 test … OK` |
| `python3 -I /tmp/llama-audit/scripts/plant.py /tmp/llq-audit/plants-old` (`llama.md` Appendix B, the relabel plants) | Control: 14 OK. `/bin/false`: errors=1, `candidate command exited with code 1`. `kind=fixes` empty: 4 shape failures. **Shapes relabelled: now FAILS** (`test_shapes_depend_on_candidate_answers`, defect 2 closed for shapes). The query relabel, reading-drop and `_compare` plants: `PLANT NOT APPLIED (matches=0)`, because `_CandidateQuery` and the stored-metadata path were deleted. Their replacements are in Appendices B and C. `align` empty: **OK**, because no query calls `align` any more, so this plant is vacuous. `LIMIT = 1`: each failure is now `candidate select page is truncated: …` (defect 4). Defect 5 reverted and both defect-4 sealed-claim plants: caught as before. |
| `python3 -I /tmp/llama-audit/scripts/boundary.py` (`llama.md` Appendix A) | 50 candidate calls (`ask` 21, `build` 4, `groups` 1, `map` 2, `open-document` 9, `read` 4, `select` 9). Shapes as before. Its `rows_equal_evaluator_reference: false` and `query_records_recipe_rules: 0` are stale probes. Rows now carry `id` and typed numbers, and the rules sit under `types`, not `rules`. Its `_compare` counter (3 `eq`, 9 `lt`) counts the script's own reference evaluation after `measure`. Appendix A replaces it. |
| `python3 -I /tmp/llama-audit/scripts/repro.py /tmp/llq-audit/repro-old` (`llama.md` Appendix C) | Same exits and refusals as at `41c775a`: complete 0, inflated seal 2 (`population mismatch: expected 72134, got 3`), 6127 removed 2, server removed 2, fix edges removed 0 with all shapes `NotSearched`, unknown subjects 0 with all `NotSearched`, `trials.run` refusal `change 6127 is absent from discussions`. Candidate calls are now 50, 50, 8, 7, 41 and 38. `candidates` is `["candidate", 2]`. The sealed-claim rows are unchanged (defect 3: exact 0 and disjoint IDs still `sealed`). |
| `python3 -I /tmp/llq-audit/scripts/boundary2.py` (Appendix A) | See "Who computes the 17 queries". |
| `python3 -I /tmp/llq-audit/scripts/dependence.py /tmp/llq-audit/dep2` (Appendix B) | See "Dependence". |
| `python3 -I /tmp/llq-audit/scripts/plant2.py /tmp/llq-audit/plants` (Appendix C) | 12 copies: control OK, 9 plants caught, 2 not caught (defects 10 and 12). |
| `python3 -I /tmp/llq-audit/scripts/repro2.py /tmp/llq-audit/repro4` (Appendix D, the integrated reproducer) | See "Integrated reproducer". |

## Who computes the 17 queries

Appendix A on the row test's fixture:

- **Every query has exactly one logged candidate command**:
  `--root $T/work/query-records-root ask --query $T/work/queries/<name>.json
  --at $T/work/query-records-pin.json --limit 1000000`. That is 17 of 17, and
  the names equal the tracked set.
- **No evaluator-side reading runs during `measure`**. Counters on
  `extract_records`, `evaluate_query` and `_compare`, active only while
  `measure` ran, recorded nothing.
- **The candidate reads the recipe.** The translated recipe has 0 fact rules
  and 18 types: 12 claim types with 41 rules in total, 3 of them `each`
  rules, and 6 metadata entity types. The build writes one `claims.json`
  under the pinned revision with 17 records. `extract_records` reads 17 on
  the same input.
- **Differential**: with attributes compared as text, the candidate's rows
  equal `evaluate_query`'s for all 17 queries. Nonzero queries:
  `default-via-member` 1 and `option-default-via-member` 1, on both sides.
- An example row: `id doc_default:field-default:llama.cpp:tools/server/README.md:10:107`,
  attributes `{"amount": 1.1, "name": "repeat_penalty"}`, and one citation
  with `record_hash`, `quote_hash` and offsets 10–107 at the built revision.

Python still does three things before the candidate runs, and none of them
reads document text:

1. `load_manual` validates the input and fills a missing `url`. It writes
   each document unchanged to the candidate's JSONL source
   (`_write_manual_candidate_source`).
2. `_candidate_recipe_from_toml` (`llama.py:1481`) copies the type, attribute,
   source, rule, `each` and `documents` declarations. It drops
   `force`, `subject`, `read_by` and `description` (the same value on every
   claim type), the `chunk`, `extract`, `index` and `acquire` tables, and maps
   custody `peer` to `Personal` (documented).
3. `_translate_candidate_query` (`llama.py:1680`) rewrites one filter form.
   A negated `eq "(none)"` on a text attribute becomes a positive `ne ""`.
   Any other use of `(none)` is refused by name. This rewrite decides one
   tracked query on the fixture (defect 9).

## Dependence

Appendix B runs `measure` once per variant on the same fixture.

| Variant | What changed | 17 queries | Shapes |
| --- | --- | --- | --- |
| control (lane binary) | nothing | count 2 | 1, 0, 1, 2, 1 |
| candidate: every `ask --query` answers no rows | the candidate | **2/17 changed**, count 0 | unchanged |
| candidate: every `ask --query` gains one planted row | the candidate | **17/17 changed**, count 19 | unchanged |
| candidate: every `ask --query` ignores filters and relations | the candidate | **7/17 changed**, count 9 | unchanged |
| candidate: `issue_number=102` answered as 101 | the candidate | unchanged | **`empty` 0 → 1** |
| `/bin/false` | the candidate | refused: `candidate command exited with code 1` | |
| Python: `extract_records` returns `[]` | Python's reading | **0/17 changed, rows identical** | unchanged |
| Python: `extract_records` drops `code_default` (Appendix D's change) | Python's reading | **0/17, rows identical** | unchanged |
| Python: `evaluate_query` returns `[]` | Python's evaluator | **0/17, rows identical** | unchanged |
| Python: `_compare` inverted | Python's comparison | **0/17, rows identical** | unchanged |

Under this audit's test, a result counts as the candidate's when three
things hold. A candidate command naming it ran. A wrongly answering
candidate changes it. A change to Python's reading does not. All 17 queries
meet the first. All 17 move under the planted-row candidate. None moves under
any Python-side change. The five shapes meet the same test: four move with
`kind=fixes` empty, as before, and `empty` moves with the redirected subject.
So "a wrongly answering candidate changes every result labelled candidate"
(defect 2) holds for all 22 labelled results.

## Planted controls in disposable copies

Appendix C extracts `quality/rewrite` and `tutorial/llama` at `HEAD` into a
new directory for each plant and applies one exact replacement to `llama.py`.
In that copy it runs `measure` once, then the whole row test.

| Plant | `measure` in the copy | Row test |
| --- | --- | --- |
| none (control) | `candidate` 2 | 14 OK |
| query rows replaced by `evaluate_query(query, extract_records(…))`, label kept, `ask --query` still runs (defect 2) | `candidate` 2 | **FAILED**: `test_candidate_queries_follow_candidate_not_python_reading`. The `ask`-empty wrapper no longer moves the count. |
| label reverted to `evaluator` | `evaluator` 2 | **FAILED** (failures=4): `'evaluator' != 'candidate'` |
| sentinel passed untranslated | `candidate` **3** (`default-via-member-word` 1) | **FAILED**: `3 != 2` in five tests |
| recipe translation drops every rule's `documents` filter | `candidate` 2 | **14 OK, not caught** (defect 10) |
| recipe translation drops every `each` | refused: `candidate command exited with code 1` (the build refuses) | FAILED (errors) |
| query page check removed (`:1823`) | 2 | **FAILED** (`page='query'`: `LlamaError not raised`) |
| select page check removed (`:1320`) | 2 | **FAILED** (`page='select'`) |
| groups page check removed (`:1352`) | 2 | **FAILED** (`page='groups'`) |
| change 6127 page check removed (`:2414`) | 2 | **FAILED** (`page='select-direct'`: `change 6127 is absent` fires instead, caught by the message regex) |
| kind groups page check removed (`:2436`) | 2 | **FAILED** (`page='groups-direct'`) |
| query reply revision check removed (`:1817`) | 2 | **14 OK, not caught** (defect 12) |

## Integrated reproducer

Appendix D. One `trials.run` on the complete fixture, then the public CLI on
the root it built.

- **The trial's own command log** (`summary["commands"]`, written by
  `trials.py`) holds 50 commands. 17 are `{candidate} --root …/query-records-root
  ask --query …/queries/<name>.json --at …/query-records-pin.json --limit
  1000000`, one per tracked query, all exit 0 and all pinned with `--at`.
  The trial summary says `computed_by: "candidate"`, count 2, nonzero
  `default-via-member` 1 and `option-default-via-member` 1.
- **The public command alone:** a tracked translated query returns total 1 at
  the pin. `--limit 1` over the 7 `word` records returns 1 row with total 7.
  Refused by name: `unknown field: attribute doc_default.nosuch`,
  `unknown field: type nosuch`, `ordered comparison lt on non-quantity
  attribute doc_default.name` and `limit must be greater than zero`.
- **A tampered claims layer is refused:** one planted attribute in
  `claims.json`, still valid JSON, gives `claims digest mismatch`. Restoring
  the bytes restores the answer.
- **The tracked files as they stand:** sent untranslated to `ask --query`,
  `default-via-member-word` returns total **1**. The translated query and
  the evaluator both return 0. The other three sentinel queries return 0
  either way. A non-negated `(none)` is refused by `llama.py`:
  `filter doc_default.value with the missing sentinel cannot be expressed`.

## Expected answers stay out of the product

- `grep -rnIi -E "repeat_penalty|penalty_repeat|6127|llama|72,?134|d0a6dfeb|\(none\)" rewrite/crates/*/src/`
  matches only Rust `None` values (`Ok(None)`, `push(None)`, `get_row_iter(None)`).
  No llama answer, count or sentinel is in the product.
- The recipe translation and the query files are inputs. The audited
  mismatch list and the sealed audit are still read only in Python.

## Defects

### Closed

**1 (B2)**, **2** and **4** of `llama.md`. See the opening table, and
"Dependence" and "Planted controls" for the evidence.

### New, non-blocking

9. **The public query command answers a tracked query file wrongly.**
   Owner: director (a bounded repair of `ceek-records/src/query.rs`, owned by
   `claims-query`). The tracked queries use `(none)` as the old atlas's
   missing-value sentinel. `ceek ask --query` treats it as literal text. A
   record that lacks the attribute then passes a negated `eq "(none)"`. On
   the fixture `default-via-member-word` answers 1, but the intended answer
   and the evaluator's are 0. `claims-query`'s contract was "a typed query in
   the tutorial/llama/queries JSON form". The 17-query path is right only
   because `llama.py` rewrites the filter first (`llama.py:1692-1711`). That
   rewrite is mechanical, and the row test catches its removal (`3 != 2`).
   But a user who runs a tracked file through the product gets a silent wrong
   count.
   - **Failing caller:** Appendix D, `cli.untranslated_sentinel["default-via-member-word"]`,
     total 1 where `translated_sentinel_per_query` gives 0.
   - **Smallest correction:** in `filter_matches`
     (`ceek-records/src/query.rs`), treat a literal text `(none)` as "the
     attribute is absent" for any kind, as the old grammar and
     `llama.py:993` do. Allow it in `validate_where` for quantity attributes,
     add a `cargo test --test query` case, then delete
     `_translate_candidate_query`. The other option is for the director to
     accept the translation and note it next to the tracked queries. Until
     then, the llama receipt must take the 17 counts from `measure`, not from
     the raw files.
10. **The fixture leaves 15 of 17 queries at zero, so it cannot see a lost
    document filter.** Owner: llama (`test_llama.py`). Dropping every
    rule's `documents` filter from the recipe translation leaves every count
    unchanged, and all 14 tests pass. So the translation's fidelity is tested
    only where the two nonzero queries reach. Correction: give the fixture a
    record that only a document filter excludes, and at least one nonzero
    answer per query family. The registered 60 candidates at scale belong to
    `REVIEW-cert-records`.
11. **An empty query answer carries no reader coverage.** Owner: director
    (`claims-query`'s `ClaimQueryReply`, `rewrite/crates/ceek/src/api.rs:929`).
    The claims layer keeps the names of documents no rule read
    (`ClaimsLayer::unread`, `ceek-corpus/src/claims.rs:78-82`). The query
    reply carries only `at`, `total` and `rows`. A total of 0 from
    `ask --query` therefore does not say what was not searched, as
    `case.llama`'s reject line requires for the shapes. Found by reading the
    code. It is unexercised here because the fixture defers nothing.
    Correction: add `unread` to the reply.
12. **No control pins the query reply's revision.** Owner: llama. Removing
    `if reply.get("at") != root.at` (`llama.py:1817`) passes the row test.
    Nit.
13. **`ask --query` is a CLI path outside the host dispatcher.** Owner:
    `clients`. `Host::query_claims` is called from `main.rs` directly. It is
    not a `Request`, not in `capabilities`, and not reachable over MCP, chat
    or HTTP. `rewrite/README.md` documents neither recipe `types` nor
    `ask --query` (rule 6). Nit for this case. `case.clients` will need it.

### Carried, unchanged

`llama.md` defects 3 (self-declared `exact`), 5 (`known_keys` short-circuit,
0 firings), 6 (absent subjects reported `NotSearched`) and 7 (seal checked
after candidate work). Appendix C of `llama.md` gives the same results as
before.

## Boundaries

- **Small and synthetic.** 3 manual files, 17 claim records, 2 nonzero
  queries, 4 issues and 3 changes. Nothing ran at 72,134 documents, the
  registered 60 candidates or the five audited mismatches. Those belong to
  `REVIEW-cert-records` under `HUMAN-data`.
- **"Computed by the candidate" is judged by dependence** (see "Dependence").
  Python still chooses the inputs, translates the recipe and rewrites one
  filter form. Those are inputs to the candidate, not a reading of the
  documents. The rewrite decides one query (defect 9).
- **Differential agreement is shown on this fixture only.** Text equality of
  attributes for all 17 queries. Chunking (`chunk.max_chars = 4096`), which
  the candidate does not apply, is untested against the old engine.
- **The product check is lexical.** The grep cannot rule out an answer
  encoded indirectly.
- The `trials.py` boundaries in `rewrite/audits/runners.md` still apply.

## Not done in this audit

- No real or private corpus, sealed row-42 audit, registered input, model or
  network was used.
- The records Appendix A caller was not rerun with
  `CEEK_LLAMA_BINARY=/bin/false`. The `/bin/false` plant in `llama.md`
  Appendix B (rerun, `errors=1`) and in Appendix B here (refused) covers that
  check.
- `node --test rewrite/ui/test.mjs` was not run. No UI file is in scope.
- Defect 11 was found by reading the code, not by a planted run.
- This row repaired nothing. It may change only this file.

## Line delta

Source: 0 lines. Tests: 0 lines. Only this file was added. The appendices
reproduce verbatim the scripts that were run, with their outputs.

## Appendix A: who computes the 17 queries (`/tmp/llq-audit/scripts/boundary2.py`)

```python
"""Who computes the 17 llama query rows at the llama-queries repair.

Run from the repository root:
    python3 -I /tmp/llq-audit/scripts/boundary2.py

Runs measure() once on the row test's own fixture through a wrapper that logs
every candidate argv.  Counts evaluator-side calls (extract_records,
evaluate_query, _compare) only while measure() runs, then, separately,
computes evaluate_query's reference and compares it with the candidate rows
per query.  Prints one JSON object.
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

during = Counter()
orig = {name: getattr(llama, name) for name in ("extract_records", "evaluate_query", "_compare")}


def counting(name):
    def call(*args, **kwargs):
        during[name] += 1
        return orig[name](*args, **kwargs)
    return call


with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    log = tmp / "argv.log"
    wrapper = tmp / "ceek"
    wrapper.write_text(f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\nexec "{BIN}" "$@"\n')
    wrapper.chmod(0o755)
    f = test_llama.LlamaFixture(tmp / "in")
    for name in orig:
        setattr(llama, name, counting(name))
    try:
        result = llama.measure(
            wrapper, manual=f.manual, discussions=f.discussions,
            recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
            workdir=tmp / "work", shape_subjects=test_llama.SUBJECTS,
        )
    finally:
        for name, fn in orig.items():
            setattr(llama, name, fn)
    calls = [c.replace(str(tmp), "$T") for c in log.read_text().splitlines()]
    recipe = json.loads((tmp / "work/query-records-recipe.json").read_text())
    claims_files = sorted(str(p.relative_to(tmp)) for p in (tmp / "work/query-records-root").rglob("claims.json"))
    claims = json.loads(next((tmp / "work/query-records-root").rglob("claims.json")).read_text())

    queries = llama.load_queries(test_llama.QUERIES)
    query_calls = {name: [c for c in calls if " ask " in f" {c} " and f"queries/{name}.json" in c]
                   for name in queries}

    records = llama.extract_records(llama.load_manual(f.manual), test_llama.RECIPE)
    reference = {name: llama.evaluate_query(q, records) for name, q in queries.items()}
    cand = result["manual"]["candidates"]

    def norm_attrs(attrs):
        return {k: str(v) for k, v in attrs.items() if v is not None and v != ""}

    differ = {}
    for name in queries:
        ref_rows = sorted(json.dumps(norm_attrs(r["attributes"]), sort_keys=True) for r in reference[name])
        cand_rows = sorted(json.dumps(norm_attrs(r["attributes"]), sort_keys=True) for r in cand["rows"][name])
        if ref_rows != cand_rows:
            differ[name] = {"evaluator": ref_rows, "candidate": cand_rows}

    report = {
        "binary": str(BIN),
        "candidate_calls": len(calls),
        "subcommands": dict(Counter(c.split()[2] for c in calls)),
        "evaluator_calls_during_measure": dict(during),
        "query_calls_per_query": {n: len(v) for n, v in query_calls.items()},
        "query_call_example": query_calls["default-via-member"][0],
        "translated_recipe_fact_rules": len(recipe["rules"]),
        "translated_types": {t["name"]: [t["kind"], len(t.get("rules", []))] for t in recipe["types"]},
        "claims_layer_files": claims_files,
        "claims_layer_records": len(claims.get("records", [])) if isinstance(claims, dict) else None,
        "claims_layer_keys": sorted(claims) if isinstance(claims, dict) else None,
        "evaluator_records": len(records),
        "candidate_per_query_nonzero": {k: v for k, v in cand["per_query"].items() if v},
        "evaluator_per_query_nonzero": {k: len(v) for k, v in reference.items() if v},
        "per_query_attribute_rows_differ": differ,
        "candidate_example_row": cand["rows"]["default-via-member"][0] if cand["rows"]["default-via-member"] else None,
    }
    print(json.dumps(report, indent=1, sort_keys=True, ensure_ascii=False))
```

Output printed one key per line, the binary path shortened to `<root>`, long values cut with `…`. Output at `355859f`:

```text
"binary": "<root>/rewrite/target/debug/ceek"
"candidate_calls": 50
"candidate_example_row": {"attributes": {"amount": 1.1, "name": "repeat_penalty"}, "citations": [{"at": {"corpus": "llama-cpp-findings", "revision": "1b445d550bba766c14860c3cf50723d18769edbc6367481b2fb0369eedc183ef", "version": 1}, "document": "llama.cpp:tools/server/README.md", "end": 107, "quote_hash": "eb03a3e4c7e18286f73e87277f9862682c2e888def93772c0146926a1f1fa097", "record_hash": "0b8d3991b4f155fa68ba01b548519520358c2162eb49cd29a8000c4a34ab6fe4", "start": 10}], "id": "doc_default:field-default:llama.cpp:tools/server/README.md:10:107", "target_type": "doc_default"}
"candidate_per_query_nonzero": {"default-via-member": 1, "option-default-via-member": 1}
"claims_layer_files": ["work/query-records-root/1b445d550bba766c14860c3cf50723d18769edbc6367481b2fb0369eedc183ef/claims.json"]
"claims_layer_keys": ["records"]
"claims_layer_records": 17
"evaluator_calls_during_measure": {}
"evaluator_per_query_nonzero": {"default-via-member": 1, "option-default-via-member": 1}
"evaluator_records": 17
"per_query_attribute_rows_differ": {}
"query_call_example": "--root $T/work/query-records-root ask --query $T/work/queries/default-via-member.json --at $T/work/query-records-pin.json --limit 1000000"
"query_calls_per_query": {"build-default-number": 1, "build-default-switch": 1, "default-direct": 1, "default-direct-word": 1, "default-via-member": 1, "default-via-member-word": 1, "endpoint-method": 1, "endpoint-unspelled": 1, "env-unspelled": 1, "field-unread": 1, "option-default-docs": 1, "option-default-help": 1, "option-default-unspelled": 1, "option-default-via-member": 1, "option-unspelled": 1, "option-values": 1, "program-unbuilt": 1}
"subcommands": {"ask": 21, "build": 4, "groups": 1, "map": 2, "open-document": 9, "read": 4, "select": 9}
"translated_recipe_fact_rules": 0
"translated_types": {"code_build_default": ["claim", 3], "code_default": ["claim", 6], "code_option": ["claim", 5], "code_reads": ["claim", 5], "code_route": ["claim", 1], "constant": ["entity", 0], "doc_build_default": ["claim", 3], "doc_default": ["claim", 3], "doc_endpoint": ["claim", 1], "doc_env": ["claim", 3], "doc_option": ["claim", 4], "doc_option_default": ["claim", 3], "doc_program": ["claim", 4], "file": ["entity", 0], "option": ["entity", 0], "program": ["entity", 0], "route": ["entity", 0], "word": ["entity", 0]}
```

## Appendix B: dependence (`/tmp/llq-audit/scripts/dependence.py`)

```python
"""Do the 17 query rows and five shapes follow the candidate, not Python?

Run from the repository root:
    python3 -I /tmp/llq-audit/scripts/dependence.py OUT

OUT must not exist.  Runs measure() on the row test's own fixture once per
variant.  Candidate-side variants keep llama.py unchanged and wrap the lane
binary so one class of command answers wrongly.  Python-side variants keep the
binary and replace evaluator-side functions for the duration of one measure().
For each variant prints the 17 per_query counts that changed against the
control (out of 17), the total, and the five shape counts.
"""

import json
import sys
from pathlib import Path

ROOT = Path.cwd()
sys.path.insert(0, str(ROOT / "quality/rewrite"))
import llama  # noqa: E402
import test_llama  # noqa: E402

BIN = ROOT / "rewrite/target/debug/ceek"
OUT = Path(sys.argv[1])
OUT.mkdir()

WRAP = """#!/usr/bin/python3 -I
import json, subprocess, sys
argv = sys.argv[1:]
{pre}
proc = subprocess.run([{bin!r}, *argv], capture_output=True)
out = proc.stdout
if proc.returncode == 0 and ({match}):
    data = json.loads(out)
    {edit}
    out = (json.dumps(data) + "\\n").encode()
sys.stdout.buffer.write(out)
sys.stderr.buffer.write(proc.stderr)
sys.exit(proc.returncode)
"""


def wrapper(name, match="False", edit="pass", pre="pass"):
    path = OUT / f"wrap-{name}"
    path.write_text(WRAP.format(bin=str(BIN), match=match, edit=edit, pre=pre))
    path.chmod(0o755)
    return path


ASK = "'ask' in argv and '--query' in argv"
CANDIDATE = {
    "control": BIN,
    "ask-empty": wrapper("ask-empty", ASK, "data['rows'] = []; data['total'] = 0"),
    "ask-inject-one-row": wrapper(
        "ask-inject", ASK,
        "data['rows'].append({'id': 'planted', 'attributes': {}, 'citations': []}); data['total'] += 1"),
    # The candidate ignores every filter and relation: it answers "all of the target type".
    "ask-ignores-filters": wrapper(
        "ask-ignores", pre=(
            "if 'ask' in argv and '--query' in argv:\n"
            "    i = argv.index('--query') + 1\n"
            "    q = json.load(open(argv[i]))\n"
            "    p = argv[i] + '.planted'\n"
            "    json.dump({'target_type': q['target_type'], 'aggregate': 'none'}, open(p, 'w'))\n"
            "    argv[i] = p")),
    # The empty shape's subject is answered as if it were issue 101.
    "select-102-answers-101": wrapper(
        "select-102", pre=(
            "argv = [a.replace('issue_number=102', 'issue_number=101') for a in argv]")),
}


def inverted(actual, op, expected):
    return not ORIG["_compare"](actual, op, expected)


ORIG = {n: getattr(llama, n) for n in ("extract_records", "evaluate_query", "_compare")}
PYTHON = {
    "python-extract_records-empty": {"extract_records": lambda docs, recipe: []},
    "python-extract_records-drops-code_default": {"extract_records": lambda docs, recipe: [
        r for r in ORIG["extract_records"](docs, recipe) if r["type"] != "code_default"]},
    "python-evaluate_query-empty": {"evaluate_query": lambda query, records: []},
    "python-_compare-inverted": {"_compare": inverted},
}


def run(name, binary, patches=None):
    f = test_llama.LlamaFixture(OUT / name / "in")
    for attr, fn in (patches or {}).items():
        setattr(llama, attr, fn)
    try:
        result = llama.measure(
            binary, manual=f.manual, discussions=f.discussions,
            recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
            workdir=OUT / name / "work", shape_subjects=test_llama.SUBJECTS)
    except llama.LlamaError as error:
        return {"refused": str(error)}
    finally:
        for attr, fn in ORIG.items():
            setattr(llama, attr, fn)
    c = result["manual"]["candidates"]
    return {
        "computed_by": c["computed_by"],
        "count": c["count"],
        "per_query": c["per_query"],
        "rows": json.dumps(c["rows"], sort_keys=True),
        "shapes": {s: [v["computed_by"], v["status"], v["count"]]
                   for s, v in result["discussions"]["shapes"].items()},
    }


results = {name: run(name, binary) for name, binary in CANDIDATE.items()}
results["bin-false"] = run("bin-false", "/bin/false")
for name, patches in PYTHON.items():
    results[name] = run(name, BIN, patches)

control = results["control"]
for name, r in results.items():
    if "refused" in r:
        print(f"{name}: refused: {r['refused']}")
        continue
    changed = [q for q in control["per_query"] if r["per_query"][q] != control["per_query"][q]]
    shapes_changed = [s for s in control["shapes"] if r["shapes"][s] != control["shapes"][s]]
    print(json.dumps({
        "variant": name, "computed_by": r["computed_by"], "count": r["count"],
        "per_query_changed": f"{len(changed)}/17",
        "rows_identical_to_control": r["rows"] == control["rows"],
        "shapes": {s: v[2] for s, v in r["shapes"].items()},
        "shapes_changed": shapes_changed,
    }))
```

Output at `355859f`:

```text
{"variant": "control", "computed_by": "candidate", "count": 2, "per_query_changed": "0/17", "rows_identical_to_control": true, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "ask-empty", "computed_by": "candidate", "count": 0, "per_query_changed": "2/17", "rows_identical_to_control": false, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "ask-inject-one-row", "computed_by": "candidate", "count": 19, "per_query_changed": "17/17", "rows_identical_to_control": false, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "ask-ignores-filters", "computed_by": "candidate", "count": 9, "per_query_changed": "7/17", "rows_identical_to_control": false, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "select-102-answers-101", "computed_by": "candidate", "count": 2, "per_query_changed": "0/17", "rows_identical_to_control": true, "shapes": {"one_hop": 1, "empty": 1, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": ["empty"]}
bin-false: refused: candidate command exited with code 1
{"variant": "python-extract_records-empty", "computed_by": "candidate", "count": 2, "per_query_changed": "0/17", "rows_identical_to_control": true, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "python-extract_records-drops-code_default", "computed_by": "candidate", "count": 2, "per_query_changed": "0/17", "rows_identical_to_control": true, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "python-evaluate_query-empty", "computed_by": "candidate", "count": 2, "per_query_changed": "0/17", "rows_identical_to_control": true, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
{"variant": "python-_compare-inverted", "computed_by": "candidate", "count": 2, "per_query_changed": "0/17", "rows_identical_to_control": true, "shapes": {"one_hop": 1, "empty": 0, "by_a_file": 1, "files_of_an_issue": 2, "openers": 1}, "shapes_changed": []}
exit 0
```

## Appendix C: planted controls (`/tmp/llq-audit/scripts/plant2.py`)

```python
"""Planted controls for REVIEW-audit-llama-queries.

Run from the repository root:  python3 -I /tmp/llq-audit/scripts/plant2.py OUT
Each plant extracts quality/rewrite and tutorial/llama at HEAD (git archive)
into OUT/<plant>, applies exact replacements to quality/rewrite/llama.py (each
must match once), then in that copy (1) runs measure() once on the row test's
fixture with the lane binary and prints the 17 queries' nonzero counts, and
(2) runs the whole row test with CEEK_LLAMA_BINARY set to the lane binary.
One line per plant and step.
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

MEASURE = r"""
import json, sys, tempfile
from pathlib import Path
sys.path.insert(0, "quality/rewrite")
import llama, test_llama
with tempfile.TemporaryDirectory() as tmp:
    f = test_llama.LlamaFixture(Path(tmp) / "in")
    try:
        r = llama.measure(sys.argv[1], manual=f.manual, discussions=f.discussions,
                          recipe=test_llama.RECIPE, queries=test_llama.QUERIES,
                          workdir=Path(tmp) / "work", shape_subjects=test_llama.SUBJECTS)
    except llama.LlamaError as e:
        print("refused:", e); sys.exit(0)
    c = r["manual"]["candidates"]
    print(json.dumps({"computed_by": c["computed_by"], "count": c["count"],
                      "nonzero": {k: v for k, v in c["per_query"].items() if v}}))
"""

PLANTS = [
    ("control-none", []),
    # Defect 2: query rows replaced by the evaluator's, label unchanged; ask --query still runs.
    ("queries-from-evaluator-relabelled", [(
        "        query_rows[name] = rows\n        per_query[name] = total\n",
        "        rows = evaluate_query(query, extract_records(docs, recipe))\n"
        "        query_rows[name] = rows\n        per_query[name] = len(rows)\n",
    )]),
    # B2 label: reverted to evaluator although the candidate answers.
    ("label-reverted-to-evaluator", [(
        '        "computed_by": "candidate",\n        "count": sum(per_query.values()),\n',
        '        "computed_by": "evaluator",\n        "count": sum(per_query.values()),\n',
    )]),
    # The (none) sentinel passed to the candidate untranslated.
    ("sentinel-untranslated", [(
        "        candidate_query = _translate_candidate_query(name, query, schema)\n",
        "        candidate_query = query\n",
    )]),
    # The recipe translation drops every rule's document filter.
    ("recipe-documents-filter-dropped", [(
        '                    out_rule["documents"] = out_documents\n',
        "                    pass\n",
    )]),
    # The recipe translation drops every each/split/item expansion.
    ("recipe-each-dropped", [(
        '                    out_rule["each"] = out_each\n',
        "                    pass\n",
    )]),
    # Defect 4: each truncation check removed in turn.
    ("query-truncation-check-removed", [(
        "        if len(raw_rows) != total:\n", "        if False:\n")]),
    ("select-truncation-check-removed", [(
        "                if len(ids) != total:\n", "                if False:\n")]),
    ("groups-truncation-check-removed", [(
        "                if len(counts) != total_groups:\n", "                if False:\n")]),
    ("direct-6127-select-check-removed", [(
        "    if len(ids) != selected_total:\n", "    if False:\n")]),
    ("direct-kind-groups-check-removed", [(
        "    if len(grouping_counts) != grouping_total:\n", "    if False:\n")]),
    # The pinned-revision check on each query reply removed.
    ("query-revision-check-removed", [(
        '        if reply.get("at") != root.at:\n', "        if False:\n")]),
]


def summary(stderr):
    keep = []
    for line in stderr.splitlines():
        if line.startswith(("OK", "FAILED", "Ran ", "FAIL:", "ERROR:")) or "Error:" in line:
            line = line.replace("test_llama.LlamaTests.", "")[:220]
            if line not in keep:
                keep.append(line)
    return " | ".join(keep)


archive = subprocess.run(["git", "archive", "HEAD", "quality/rewrite", "tutorial/llama"],
                         cwd=ROOT, capture_output=True, check=True).stdout
only = set(sys.argv[2:])
for name, edits in PLANTS:
    if only and name not in only:
        continue
    copy = OUT / name
    copy.mkdir()
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(copy, filter="data")
    path = copy / "quality/rewrite/llama.py"
    text = path.read_text(encoding="utf-8")
    ok = True
    for old, new in edits:
        if text.count(old) != 1:
            print(f"{name}: PLANT NOT APPLIED (matches={text.count(old)})")
            ok = False
            break
        text = text.replace(old, new)
    if not ok:
        continue
    path.write_text(text, encoding="utf-8")
    env = dict(os.environ, CEEK_LLAMA_BINARY=str(BIN))
    m = subprocess.run([sys.executable, "-I", "-c", MEASURE, str(BIN)], cwd=copy,
                       capture_output=True, text=True, env=env)
    print(f"{name} measure: {(m.stdout.strip() or m.stderr.strip().splitlines()[-1])[:300]}")
    t = subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "quality/rewrite",
                        "-p", "test_llama.py"], cwd=copy, capture_output=True, text=True, env=env)
    print(f"{name} row test: exit {t.returncode} {summary(t.stderr)}", flush=True)
```

Lines longer than 400 characters are cut with `…`; the last line is the shell's exit status. Output at `355859f`:

```text
control-none measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
control-none row test: exit 0 Ran 14 tests in 68.500s | OK
queries-from-evaluator-relabelled measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
queries-from-evaluator-relabelled row test: exit 1 FAIL: test_candidate_queries_follow_candidate_not_python_reading (test_candidate_queries_follow_candidate_not_python_reading) | AssertionError: {'bui[114 chars]er': 0, 'default-via-member-word': 0, 'endpoin[252 chars]': 0} != {'bui[114 chars]er': 1, 'default-via-member-word': 0, 'endpoin[252 chars]': 0} | Ran 14 tests in 75.516s | FAILED (failures …
label-reverted-to-evaluator measure: {"computed_by": "evaluator", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
label-reverted-to-evaluator row test: exit 1 FAIL: test_author_and_file_queries_all_five_shapes (test_author_and_file_queries_all_five_shapes) | AssertionError: 'evaluator' != 'candidate' | FAIL: test_candidate_queries_follow_candidate_not_python_reading (test_candidate_queries_follow_candidate_not_python_reading) | FAIL: test_candidate_queries_logged_and_computed_by_candidate (test_candidate_quer …
sentinel-untranslated measure: {"computed_by": "candidate", "count": 3, "nonzero": {"default-via-member": 1, "default-via-member-word": 1, "option-default-via-member": 1}}
sentinel-untranslated row test: exit 1 FAIL: test_audited_mismatches_are_separate_and_must_match_candidates (test_audited_mismatches_are_separate_and_must_match_candidates) | AssertionError: 3 != 2 | FAIL: test_author_and_file_queries_all_five_shapes (test_author_and_file_queries_all_five_shapes) | FAIL: test_candidate_queries_logged_and_computed_by_candidate (test_candidate_queries_logged_and_com …
recipe-documents-filter-dropped measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
recipe-documents-filter-dropped row test: exit 0 Ran 14 tests in 76.504s | OK
recipe-each-dropped measure: refused: candidate command exited with code 1
recipe-each-dropped row test: exit 1 ERROR: test_absent_coverage_empty_is_not_searched (test_absent_coverage_empty_is_not_searched) | llama.LlamaError: candidate command exited with code 1 | ERROR: test_audited_mismatches_are_separate_and_must_match_candidates (test_audited_mismatches_are_separate_and_must_match_candidates) | ERROR: test_author_and_file_queries_all_five_shapes (test_author_and_fil …
query-truncation-check-removed measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
query-truncation-check-removed row test: exit 1 FAIL: test_truncated_selection_group_and_query_pages_refused_by_name (test_truncated_selection_group_and_query_pages_refused_by_name) (page='query') | AssertionError: LlamaError not raised | Ran 14 tests in 87.465s | FAILED (failures=1)
select-truncation-check-removed measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
select-truncation-check-removed row test: exit 1 FAIL: test_truncated_selection_group_and_query_pages_refused_by_name (test_truncated_selection_group_and_query_pages_refused_by_name) (page='select') | AssertionError: LlamaError not raised | FAIL: test_truncated_selection_group_and_query_pages_refused_by_name (test_truncated_selection_group_and_query_pages_refused_by_name) | Ran 14 tests in 76.139s …
groups-truncation-check-removed measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
groups-truncation-check-removed row test: exit 1 FAIL: test_truncated_selection_group_and_query_pages_refused_by_name (test_truncated_selection_group_and_query_pages_refused_by_name) (page='groups') | AssertionError: LlamaError not raised | Ran 14 tests in 83.231s | FAILED (failures=1)
direct-6127-select-check-removed measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
direct-6127-select-check-removed row test: exit 1 FAIL: test_truncated_selection_group_and_query_pages_refused_by_name (test_truncated_selection_group_and_query_pages_refused_by_name) (page='select-direct') | llama.LlamaError: change 6127 is absent from discussions | AssertionError: "select page is truncated" does not match "change 6127 is absent from discussions" | Ran 14 tests in 82.023s | FAILE …
direct-kind-groups-check-removed measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
direct-kind-groups-check-removed row test: exit 1 FAIL: test_truncated_selection_group_and_query_pages_refused_by_name (test_truncated_selection_group_and_query_pages_refused_by_name) (page='groups-direct') | AssertionError: LlamaError not raised | Ran 14 tests in 77.966s | FAILED (failures=1)
query-revision-check-removed measure: {"computed_by": "candidate", "count": 2, "nonzero": {"default-via-member": 1, "option-default-via-member": 1}}
query-revision-check-removed row test: exit 0 Ran 14 tests in 83.541s | OK
exit 0
```

## Appendix D: integrated reproducer (`/tmp/llq-audit/scripts/repro2.py`)

```python
"""Integrated reproducer for REVIEW-audit-llama-queries.

Run from the repository root:  python3 -I /tmp/llq-audit/scripts/repro2.py OUT
OUT must not exist.  Fixtures come from test_llama's own writers.

1. trials.run on the complete fixture: the trial's own command log must hold
   one `ask --query` per tracked query at the built pin, and the summary must
   say computed_by candidate with the per-query counts.
2. In the query root that run built, the public CLI on its own: one tracked
   query, an unknown attribute, an ordered comparison of text, a limit below
   the total, a tampered claims layer, and the four tracked (none) sentinel
   queries sent untranslated, against llama.py's translated per-query counts.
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
import llama  # noqa: E402
import test_llama  # noqa: E402
from trials import run  # noqa: E402

BIN = ROOT / "rewrite/target/debug/ceek"
OUT = Path(sys.argv[1])
OUT.mkdir()
RECIPE = ROOT / "tutorial/llama/llama-cpp-findings.recipe.toml"
QUERIES = ROOT / "tutorial/llama/queries"
report = {"binary_sha256": hashlib.sha256(BIN.read_bytes()).hexdigest()}

# ------------------------------------------------------------------ 1. trial
f = test_llama.LlamaFixture(OUT / "trial" / "in")
files = llama.write_case(OUT / "trial" / "case", candidate_binary=BIN, candidate_revision="3" * 40,
                         manual=f.manual, discussions=f.discussions, recipe=RECIPE,
                         queries=QUERIES, subjects=f.subjects, ceilings=test_llama.CEILINGS)
summary = run(files["candidate"], files["case"], files["assets"], files["grant"],
              OUT / "trial" / "out", ceilings=test_llama.CEILINGS)
commands = summary["commands"]
asks = [c["argv"] for c in commands if "ask" in c["argv"] and "--query" in c["argv"]]
names = sorted(Path(a[a.index("--query") + 1]).stem for a in asks)
report["trial"] = {
    "commands": len(commands),
    "subcommands": sorted({c["argv"][3] if c["argv"][1] == "--root" else c["argv"][1] for c in commands}),
    "ask_query_commands": len(asks),
    "ask_query_names_equal_tracked": names == sorted(llama.load_queries(QUERIES)),
    "ask_query_all_exit_0": all(c["exit_code"] == 0 for c in commands if c["argv"] in asks),
    "ask_query_example": " ".join(asks[0]) if asks else None,
    "every_ask_pinned_with_at": all("--at" in a for a in asks),
}


def find(obj, key):
    if isinstance(obj, dict):
        if key in obj and isinstance(obj[key], dict) and "computed_by" in obj[key]:
            return obj[key]
        for v in obj.values():
            r = find(v, key)
            if r is not None:
                return r
    elif isinstance(obj, list):
        for v in obj:
            r = find(v, key)
            if r is not None:
                return r
    return None


c = find(summary["results"], "candidates")
report["trial"]["summary_candidates"] = None if c is None else {
    "computed_by": c["computed_by"], "count": c["count"],
    "nonzero": {k: v for k, v in c.get("per_query", {}).items() if v}}

# ------------------------------------------------------------------ 2. CLI
work = OUT / "cli"
measured = llama.measure(BIN, manual=f.manual, discussions=f.discussions, recipe=RECIPE,
                         queries=QUERIES, workdir=work, shape_subjects=test_llama.SUBJECTS)
root = work / "query-records-root"
pin = work / "query-records-pin.json"


def ceek(*args, cwd=ROOT):
    p = subprocess.run([str(BIN), "--root", str(root), *map(str, args)], capture_output=True,
                       text=True, cwd=cwd)
    out = None
    if p.returncode == 0:
        d = json.loads(p.stdout)
        out = {"total": d["total"], "rows": len(d["rows"]), "at_equals_pin": d["at"] == json.loads(pin.read_text())}
    return {"exit": p.returncode, "out": out, "stderr": (p.stderr.strip().splitlines() or [""])[-1][:200]}


def qfile(name, q):
    path = OUT / f"{name}.json"
    path.write_text(json.dumps(q))
    return path


cli = {}
cli["tracked_default_via_member_translated"] = ceek("ask", "--query", work / "queries/default-via-member.json", "--at", pin)
cli["all_word_limit_1"] = ceek("ask", "--query", qfile("all", {"target_type": "word"}), "--at", pin, "--limit", "1")
cli["unknown_attribute"] = ceek("ask", "--query", qfile("unk", {"target_type": "doc_default", "filters": [
    {"attribute": "nosuch", "op": "eq", "value": "x"}]}), "--at", pin)
cli["ordered_text"] = ceek("ask", "--query", qfile("ord", {"target_type": "doc_default", "filters": [
    {"attribute": "name", "op": "lt", "value": "x"}]}), "--at", pin)
cli["unknown_type"] = ceek("ask", "--query", qfile("unt", {"target_type": "nosuch"}), "--at", pin)
cli["limit_0"] = ceek("ask", "--query", qfile("all0", {"target_type": "doc_default"}), "--at", pin, "--limit", "0")
# The four tracked sentinel queries, untranslated, straight to the candidate.
cli["untranslated_sentinel"] = {
    n: ceek("ask", "--query", QUERIES / f"{n}.json", "--at", pin)["out"]
    for n in ("build-default-switch", "default-direct-word", "default-via-member-word", "option-values")}
cli["translated_sentinel_per_query"] = {
    n: measured["manual"]["candidates"]["per_query"][n]
    for n in ("build-default-switch", "default-direct-word", "default-via-member-word", "option-values")}
# Tamper the claims layer of the pinned revision, keeping valid JSON.
claims_path = next(root.rglob("claims.json"))
backup = claims_path.read_bytes()
data = json.loads(backup)
data["records"][0]["attributes"] = dict(data["records"][0]["attributes"], planted="x")
claims_path.write_text(json.dumps(data))
cli["tampered_claims_layer"] = ceek("ask", "--query", work / "queries/default-via-member.json", "--at", pin)
claims_path.write_bytes(backup)
cli["restored_claims_layer"] = ceek("ask", "--query", work / "queries/default-via-member.json", "--at", pin)
report["cli"] = cli

# A non-negated sentinel cannot be expressed: refused by name, not defaulted.
try:
    llama._translate_candidate_query("plant", {"target_type": "doc_default", "filters": [
        {"attribute": "value", "op": "eq", "value": "(none)"}]}, {"doc_default": {"value": "text"}})
    report["nonnegated_sentinel"] = "translated"
except llama.LlamaError as error:
    report["nonnegated_sentinel"] = f"refused: {error}"

print(json.dumps(report, indent=1, sort_keys=True, ensure_ascii=False))
```

Output at `355859f`:

```text
{
 "binary_sha256": "e774249d57caee14118f3fabec0f7b7739189a25f7e98d5db29097ee7a21a2db",
 "cli": {
  "all_word_limit_1": {
   "exit": 0,
   "out": {
    "at_equals_pin": true,
    "rows": 1,
    "total": 7
   },
   "stderr": ""
  },
  "limit_0": {
   "exit": 1,
   "out": null,
   "stderr": "    limit must be greater than zero"
  },
  "ordered_text": {
   "exit": 1,
   "out": null,
   "stderr": "    ordered comparison lt on non-quantity attribute doc_default.name"
  },
  "restored_claims_layer": {
   "exit": 0,
   "out": {
    "at_equals_pin": true,
    "rows": 1,
    "total": 1
   },
   "stderr": ""
  },
  "tampered_claims_layer": {
   "exit": 1,
   "out": null,
   "stderr": "    claims digest mismatch"
  },
  "tracked_default_via_member_translated": {
   "exit": 0,
   "out": {
    "at_equals_pin": true,
    "rows": 1,
    "total": 1
   },
   "stderr": ""
  },
  "translated_sentinel_per_query": {
   "build-default-switch": 0,
   "default-direct-word": 0,
   "default-via-member-word": 0,
   "option-values": 0
  },
  "unknown_attribute": {
   "exit": 1,
   "out": null,
   "stderr": "    unknown field: attribute doc_default.nosuch"
  },
  "unknown_type": {
   "exit": 1,
   "out": null,
   "stderr": "    unknown field: type nosuch"
  },
  "untranslated_sentinel": {
   "build-default-switch": {
    "at_equals_pin": true,
    "rows": 0,
    "total": 0
   },
   "default-direct-word": {
    "at_equals_pin": true,
    "rows": 0,
    "total": 0
   },
   "default-via-member-word": {
    "at_equals_pin": true,
    "rows": 1,
    "total": 1
   },
   "option-values": {
    "at_equals_pin": true,
    "rows": 0,
    "total": 0
   }
  }
 },
 "nonnegated_sentinel": "refused: query plant: filter doc_default.value with the missing sentinel cannot be expressed",
 "trial": {
  "ask_query_all_exit_0": true,
  "ask_query_commands": 17,
  "ask_query_example": "{candidate} --root {output}/llama-rctl3lm6/query-records-root ask --query {output}/llama-rctl3lm6/queries/build-default-number.json --at {output}/llama-rctl3lm6/query-records-pin.json --limit 1000000",
  "ask_query_names_equal_tracked": true,
  "commands": 50,
  "every_ask_pinned_with_at": true,
  "subcommands": [
   "ask",
   "build",
   "groups",
   "map",
   "open-document",
   "read",
   "select"
  ],
  "summary_candidates": {
   "computed_by": "candidate",
   "count": 2,
   "nonzero": {
    "default-via-member": 1,
    "option-default-via-member": 1
   }
  }
 }
}
```
