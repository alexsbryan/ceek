# Audit: the offline path from empty roots (REVIEW-audit-breadth-2)

Audited at lane commit `78e9273a0bb63eca2083ef820709ae7be6a5060c` on
2026-12-21. The audit covers the four rows `wire`, `groups`, `report` and
`drb-inputs` in `ralph/next/ceek-breadth/STATE.md`. Paths are relative to
`rewrite/crates/` unless they start at the repository root.

**Verdict: closed. No requirement failed.** Every documented command ran from
empty roots. Selection IDs, totals and the pin were identical after package
install. Every tampered report and every forged checkpoint was refused
without a write, including a forged supported claim on a real span whose
checkpoint checksum was recomputed. Findings 4, 7, 8 and 9 of
[breadth.md](breadth.md) hold against the code. Of 15 planted mutants, 13
were caught by the rows' own tests. The two survivors are test gaps over
correct code (findings 10 and 11). They and findings 12–14 do not block and
are routed below. Synthetic runs here establish no tutorial or benchmark
parity.

## Ledger

| Row | Unit commit | Paths touched (all owned by the row) | Signature or interface | Source / test lines (claimed = measured) | Mutants caught |
| --- | --- | --- | --- | --- | --- |
| wire | `19309ad` | `ceek/src/main.rs`, `ceek/src/lib.rs`, `ceek/tests/breadth.rs`, `ceek/tests/checkpoint_guard.rs` (100% rename from `quality/rewrite/checkpoint_guard.rs`), `rewrite/README.md` | CLI `select`, `verify-package`, `verify-run`; `ceek::{select, verify_package, verify_run}`; `resume`/`reuse` call `Run::verify` first | +155−30 / +399 (+0 rename); README +55−1 | 4 of 5 (wire-5 survives `breadth.rs`; caught by the probe) |
| groups | `26997d9` | `ceek-records/src/groups.rs`, `ceek-records/src/lib.rs`, `ceek-records/src/select.rs`, `ceek/tests/groups.rs` | `groups(&[Document], &BTreeMap<String, String>, Option<&str>, &str, usize, usize) -> Result<Groups, Refusal>`; `Groups { matched, missing, total_groups, counts: Vec<(String, usize)> }` | +111−19 / +246 | 2 of 2 |
| report | `7021c48` | `ceek-research/src/lib.rs`, `ceek-research/src/report.rs`, `ceek/tests/report.rs` | `Run::render_verified(&self, &impl ResearchPort, &Plan) -> Result<String, Refusal>` | +309 / +337 | 3 of 3 |
| drb-inputs | `dbd1f4b` | `quality/rewrite/drb_inputs.py`, `quality/rewrite/test_drb_inputs.py` | `load_tasks(suite, path, manifest) -> list[tuple[int, str]]`; CLI `suite path` | +208 / +246 | 3 of 4 (drb-2 survives) |

The line counts come from `git diff -M --numstat <c>^ <c>`. Each matches its
commit body. Every unit file is byte-identical at `78e9273` to its unit
commit: `git diff --stat <c> HEAD -- <row paths>` printed nothing for all
four. No manifest or lockfile moved:
`git diff --stat df2a550 HEAD -- rewrite/Cargo.toml rewrite/Cargo.lock rewrite/crates/*/Cargo.toml`
printed nothing. `git diff --stat 8b52b6d HEAD` lists only the four rows'
files and the director (`7aa1896`) and `REVIEW-boundaries` (`b197632`)
commits. Those two touch only queue, route, milestone, PATH and their own
audit files. Each unit commit body records a failing command, a passing
command, skipped proof and the line delta. `groups.rs` and `report.rs` name
no `std::` path, and both crates keep `#![no_std]`.

## Commands run

| Command (from) | Result |
| --- | --- |
| `cargo test --locked --test checkpoint_guard --test breadth --test groups --test report --test select --test replay --test package --test jsonl` (`rewrite/`) | passed: 2 + 3 + 7 + 4 + 5 + 6 + 4 + 2 = 33 tests |
| `python3 -m unittest discover -s quality/rewrite -p test_drb_inputs.py` (root) | 15 tests OK |
| `python3 -m unittest discover -s quality/rewrite` (root) | 24 tests OK |
| `python3 quality/rewrite/route.py` (root) | `85 rows reach REVIEW-close, 17 checks assigned` |
| `cargo check --locked --offline --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (`rewrite/`) | passed |
| `cargo test --locked --test zz_audit_breadth2 -- --nocapture --test-threads 1` (`rewrite/`, temporary probe below) | 6 passed; observations below |
| Mutation runs with `--no-fail-fast` (table below) | 13 of 15 mutants caught |
| `cargo xtask rewrite` (root, clean tree after deleting the probe) | exit 0, `passed`; 27 test binaries ok; `local_model` ignored because it needs a named local model server |

### The probe

The probe was a temporary file `ceek/tests/zz_audit_breadth2.rs`. It drove
`env!("CARGO_BIN_EXE_ceek")` in child processes with `env_clear()`, a fresh
`tempdir` as working directory, and relative roots that did not exist
beforehand. It was deleted before `cargo xtask rewrite`. Its key steps:

1. **README JSONL session.** It wrote the README's `recipe.json`,
   `records.jsonl` and `plan.json` verbatim (`rewrite/README.md` lines
   71–116). It then ran `build`, five `select` queries, `pack`,
   `verify-package` with no root, `install` into a second empty root
   `clean`, the same five queries, `ask record.cost` in both roots,
   `research`, and `verify-run` in both roots.
2. **README four cases.** It ran sections 1–4 with the Falkirk and Wessex
   fixtures, replacing `jq` with `serde_json`.
3. **Forged supported claim.** On a finished Falkirk `first.json` run, it
   edited the run, recomputed the checksum and wrote a consistent
   checkpoint:

   ```rust
   fn reseal(dir: &Path, run: &Value) {
       let run: Run = serde_json::from_value(run.clone()).unwrap();
       let checksum = format!("{:x}", Sha256::digest(serde_json::to_vec(&run).unwrap()));
       write(&dir.join("checkpoint.json"),
             &json!({"version": 1, "checksum": checksum, "run": run}));
   }
   ```

   - Forgery `passed-supported`: the `£223,400` claim gets
     `verdict = "Passed"` and `reason = "two independent origins"`. Every
     admission of that fact gets `check.support = "Supported"`. Its
     citation is the real span `act-and-construction.md` 1077..1138, left
     unchanged.
   - Forgery `wrong-amount-passed`: the same claim and its admissions are
     set to `£223,401` on the same real span, with `Passed` and
     `Supported`.
   - Paused run: round 1 support was already `Supported` on every
     admission, so the probe set the first admission to `Contradicted`
     and resealed the checkpoint.
4. **Nondeterministic port.** A `ResearchPort` answers with
   `ceek_evidence::support` on even calls and `Unknown` on odd calls. The
   probe passed it to `Run::verify` and `Run::render_verified` on a
   genuine finished run.
5. **Scalars and full-pin selection.** Records carry
   `"flag":true,"n":5`, `"flag":"true","n":"5"`, and a key `only` held by
   one non-matching record.

## Observations

| Check | Observed |
| --- | --- |
| IDs and totals across install | All five selections were equal before and after install, including `at`. Revision `b741399e…`; `author=Ada --contains note --limit 1` gave `total 2, ids ["a"]`; no filter gave `3, [a,b,c]`; `kind=memo` gave `1, [c]`; `author=Grace kind=letter` gave a true zero; `--contains gamma` gave `1, [c]`. `ask record.cost` returned 3 rows, equal in both roots. `pack` and `install` echoed the build reference. |
| Report pin | `verify-run` returned the report unchanged in the build root. It did the same in the reinstalled root, which holds the same revision. |
| Tampered report | Quote edit: `round 1 does not match replay`. Verdict `Passed`: `run state does not match replay`. Empty gaps with a new reason: `run state does not match replay`. The file trees of the root and the run were byte-identical before and after. |
| No inputs fetched | All admitted origins (`https://example.test/a`, `/b`, `/c`) are records of the pinned build. Input files were byte-identical after the session. No child got an environment variable or a reader flag. The only network code in the workspace is `ceek/src/model.rs`: `ureq` with `try_proxy_from_env(false)` to `http://127.0.0.1:{port}`, built only when `--reader-model` and `--local-reader-port` are both given. `drb_inputs.py` imports only `argparse, hashlib, json, os, re, sys, tomllib, collections.abc, pathlib`. |
| Forged supported claim, consistent checksum | `reuse` refused `passed-supported` (`run state does not match replay`) and `wrong-amount-passed` (`round 1 does not match replay`). `saved/CURRENT` was never created, and the sealed checkpoint stayed byte-identical. `verify-run` on each forged report gave the same errors. The paused forgery was refused by both bare `resume` and `resume --plan` (`round 1 does not match replay`), with no `report.json` and an unchanged checkpoint. The corpus root's file tree was unchanged. After the genuine checkpoint was restored, `reuse` succeeded. |
| `checkpoint_guard` | `paused_checkpoint_must_replay` and `finished_checkpoint_must_replay` pass. Each asserts no `report.json` or destination `CURRENT` and an unchanged checkpoint. |
| README §1 Falkirk | The row is `tram.cost / Port Falkirk / £223,400`, with check `Reopened, Supported`. Passage quote: "final construction cost to the council was therefore £223,400". `£223,401` on the same span gives `Reopened, Contradicted`; with `--citation-only` it gives `Reopened, Unassessed`. `rebuild` returned the build reference. |
| README §2 reuse | `research --step` paused, and `resume` finished. `reuse` produced `saved-93f99fad…`. With the first corpus and run moved away, `second.json` found `£223,400`, `£88,500`, `Amelia Voss` and `2,314,807`, all `CouldNotJudge`. |
| README §3 Wessex | After reinstalling into an empty root, `coin.material gold` returned Coenwulf gold mancus (Down 5) and Offa gold imitation dinar (Down 4), the same as the build root. `attribution.scholar Efe` returned `SearchedNotFound`, 0 rows. |
| README §4 metadata | Metadata change: `flagged true, answer_changed false`. The pinned citation reread unchanged. After restore: `flagged false`. |
| Nondeterministic support | `verify`: `Err(Invalid("round 1 does not match replay"))`. `render_verified`: the same. Both fail closed. |

## Breadth findings 4, 7, 8 and 9 against the implementations

- **4. Conflicting metadata: closed at `19309ad`.** `ceek/src/main.rs:151-155`
  refuses `--metadata` when the source is a file. `Recipe::sources` accepts
  a file only with a `.jsonl` extension (`ceek-corpus/src/recipe.rs:50-55`).
  The refusal comes before `store.build`. The probe saw
  `--metadata cannot be combined with a .jsonl source` and an unchanged
  `CURRENT`. Mutant wire-3 was caught by `breadth.rs` and the probe. A
  metadata file naming a missing document is still refused. Markdown
  documents start with empty metadata (`recipe.rs:75`), so the replacement
  there overwrites nothing.
- **7. Full-pin selection: closed for the host at `19309ad`.**
  `ceek::select` (`ceek/src/lib.rs:164-178`) passes `snapshot.documents()`,
  the whole pinned set. `select flag=true only=x` returned a true zero,
  not `unknown field`, and `absent=x` was refused as `unknown field: absent`.
  `groups` shares `validate` and `known_key` and applies `by` to the slice
  it is given. Over the full set it gave
  `matched 2, missing 2, total_groups 0` for a key carried only outside
  the match. `groups` is not yet exposed by the host; `demo-cli` must pass
  the full pinned set there too. Test gap: finding 10.
- **8. Deterministic replay support: holds.** `Run::verify` replays
  `advance`, which calls `support`. `render_verified` calls `verify` and
  then recomputes `port.support` for every witness and compares it with
  the admission (`ceek-research/src/report.rs:97-114`). The probe's flaky
  port was refused by both. The host port uses the deterministic
  `ceek_evidence::support` (`ceek/src/lib.rs:30-34`).
- **9. JSONL documentation: closed at `19309ad`.** `rewrite/README.md`
  lines 67–119 document `.jsonl` build, `select`, `verify-package` and
  `verify-run`. The probe ran them verbatim, and every documented output
  shape held. Doc defect: finding 13.

## Mutants

Each mutant was planted alone with `sed`, run, then removed with
`git checkout --`. `git status --short` showed only the probe between runs.

| Mutant | Planted change | Caught by |
| --- | --- | --- |
| wire-1 | `resume` skips `run.verify` | `paused_checkpoint_must_replay`, `cli_resume_and_reuse_reject_inconsistent_checkpoints_before_writing`, probe forged claim |
| wire-2 | `reuse` skips `run.verify` | `finished_checkpoint_must_replay` ("reuse accepted inconsistent evidence"), `cli_resume_and_reuse_…`, probe forged claim |
| wire-3 | `--metadata` refusal always passes (`ensure!(true, …)`) | `jsonl_build_select_package_verify_and_metadata_refusal`, probe |
| wire-4 | `verify_run` opens `store.current()` instead of the report pin | `verify_run_uses_report_pin_and_rejects_tampering` |
| wire-5 | host `select` first narrows to documents matching the first field, then selects on that subset | **survived `breadth.rs`**; caught only by the probe (`flag=true only=x` refused as unknown) |
| groups-1 | absent `by` counted as a `""` group | `absent_and_blank_metadata_are_distinct`, `pages_groups_by_key_and_counts_all_matches_before_paging` |
| groups-2 | `total_groups` counted from the page | three tests, including `ninety_three_matches_with_a_ten_group_page` |
| report-1 | `render_verified` skips `verify` | `rejects_paused_forged_changed_plan_and_wrong_pin`, `renders_finished_run_deterministically_and_reopens_every_witness` |
| report-2 | `render_verified` accepts an unfinished run | `rejects_paused_forged_changed_plan_and_wrong_pin` |
| report-3 | `escape` returns the text unchanged | `renders_disputed_single_source_gaps_unicode_and_hostile_markdown` |
| drb-1 | DRB-I digest check disabled | `test_drb1_rejects_bad_digest` |
| drb-2 | DRB-I duplicate-id check disabled | **survived** (finding 11) |
| drb-3 | DRB-II blank `content.task` accepted | `test_drb2_rejects_empty_or_missing_task`, `test_drb2_sentinels_never_leak_in_output_or_errors` |
| drb-4 | DRB-II duplicate-idx check disabled | `test_drb2_rejects_duplicate_and_missing_selected_ids` |
| probe | wire-1, wire-2 and wire-3 also failed the probe | as listed |

## Verdict per exercised case

These verdicts cover only what this audit exercised. They are not receipts.
The receipts in `quality/rewrite/proofs/` stay with the final reviewers on
the pinned candidate.

| Case | Exercised here | Verdict at this scope | Outstanding proof |
| --- | --- | --- | --- |
| falkirk | Raw Markdown build in an empty root, offline rebuild, reopen, `£223,401` on a real span (citation only, contradicted), four facts in the follow-up | passed | A missing document failing reopen was not exercised here |
| reuse | Interrupt, resume, reuse into a new corpus, follow-up offline with the first corpus moved; forged supported claim, tampered checkpoint, changed plan and moved `CURRENT` refused before writes | passed | Same-origin corroboration is covered by existing tests, not rerun separately here |
| portability (slice) | JSONL and Wessex packages: `verify-package` without a root, install into an empty root, identical selections, answers and pins | passed for the synthetic slice | Permitted-layer independence and recall on real data need the data trial |
| congress | `groups` and `select` on synthetic records: totals before paging, absent versus blank, true zeros, 93 matches with a 10-group page | could not judge | Pinned 17,967 / 4,906 / 137 counts and the speech-to-trade join need real data; `groups` is not in the CLI yet (`demo-cli`); joins belong to `links` |
| research (slice) | `render_verified` rejection of paused, forged, changed-plan and wrong-pin runs; hostile Markdown; Unknown kept; nondeterministic support refused | could not judge | No CLI render yet (`demo-cli`); mock, multi-corpus and web paths, four verdicts and drills are unexercised |
| drb1, drb2 | Synthetic input isolation suite (15 tests) and four mutants | could not judge | No real inputs, digest path on the registered query file, pairs, judge or scores. Synthetic runs never establish benchmark parity |

## Findings

None blocks. Numbering continues from [breadth.md](breadth.md).

10. **`breadth.rs` does not pin full-pin selection.** The comment at
    `breadth.rs:128` says "A key present on only one document is still
    known against the full pinned set". But `edition` is carried by `doc-a`,
    which is inside the `author=Ada` match, so mutant wire-5 passes all
    three wire tests. The implementation is correct (probe, finding 7).
    Owner: `demo-cli`, through `ceek/tests/demo_path.rs`. Smallest
    correction: add a record whose key no matching record carries, e.g.
    `{"id":"doc-d",…,"kind":"memo","only":"x"}`, and assert that
    `select --field author=Ada --field only=x --limit 5` gives `total 0`,
    not `unknown field`. Do the same for `groups --by only` once it is
    exposed.
11. **`test_drb_inputs.py` does not discriminate the DRB-I duplicate
    refusal.** `test_drb1_rejects_duplicate_missing_and_unpinned_ids` pairs
    `[row, row]` with pin `[1, 2]`, so it fails on the missing ID 2
    whether or not the duplicate check runs. With mutant drb-2, pin `[1]`
    over `[row, row]` returned `[(1, 'p')]`. The real code refuses it with
    `drb1 duplicate id 1`. The registered query file is digest-pinned, so
    a duplicate could reach the product only if the pinned file had one.
    Owner: `drb-inputs` files (row closed), routed to the director.
    Smallest correction: change `pins` to `[[1], [1, 2], [1]]` and the
    duplicate case to `assertRaisesRegex(ValueError, "duplicate")`.
12. **`verify-run` exits 0 on a paused run.** It verifies a prefix, so a
    paused checkpoint's `run` saved as a report verifies, with
    `"finished": false` in the output. Nothing is promoted, but a caller
    reading only the exit status may take it as a verified final report.
    `render_verified` already refuses unfinished runs. Owner: `demo-cli`
    (owns `ceek/src/lib.rs` and `main.rs`). Suggested change: refuse
    `verify-run` unless `run.finished`, or document that it accepts
    prefixes.
13. **The README uses `$bin` before defining it.** The JSONL section
    (`rewrite/README.md:71`) says "with `$bin` built as above", but
    `bin="$PWD/target/debug/ceek"` first appears at line 135, in the later
    section. Owner: `demo-cli` (owns the README). Correction: add
    `cargo build --locked -p ceek` and `bin="$PWD/target/debug/ceek"` to
    the JSONL section, or move them above it.
14. **JSONL metadata loses scalar type.** `"flag":true` and
    `"flag":"true"`, and likewise `5` and `"5"`, are stored as the same
    string and both match `select --field flag=true --field n=5`
    (`total 2`). This matches "kept as written" in `Recipe::sources` and
    the string-valued `Document::metadata`. Noted for `links`, whose exact
    equijoin will treat them as equal keys.

## Outstanding proof

- No input fetch was shown by construction and observation: cleared
  environments, no reader flags, admitted origins inside the pin,
  unchanged inputs and the code inventory above. It was not shown with a
  network sandbox. `unshare` was not available to this session.
- `local_model` stays ignored. No live model, Mac build, real corpus,
  DRB input, judge or score was used.
- `groups` and `render_verified` are library-only until `demo-cli`
  exposes them. Their CLI behavior, and the README session for them, are
  unproven.
