# Audit: evidence and state (REVIEW-audit-state)

Audited at lane commit `c3c9e068df7ec9b692900414e8192296bc434125` on
2026-12-22. The B1 repair was re-verified the same day at lane commit
`5c12b4e526790a10ac48555b49a7f9d690146d5a`. The audit covers the four
contracts that precede this row in `ralph/next/ceek-breadth/STATE.md`:
identity, history, gaps and retrieval. Paths are relative to
`rewrite/crates/` unless they start at the repository root.

**Verdict: closed. The one blocking defect (B1) was repaired in `5c12b4e`
and re-verified (see [B1 re-verification](#b1-re-verification-at-5c12b4e)).
Findings 2–4 do not block and stay routed to `graph` and `dispatch`.** All
four row tests, `cargo xtask rewrite`, the four-core Wasm check and the
integrated reproducer passed. Six planted mutants were each caught. Across
one word edit, the reproducer keeps an archived receipt, disambiguates a
speaker, finds a semantic hit and resumes an interrupted gap search. Cached
receipts, journal findings, checkpoints, embeddings and the derived word
index gain no authority: each is re-verified against its pin or refused.
B1 was in the gaps contract. When a broadened follow-up found something, the
run silently dropped the gap for the narrower target it was asked, and the
rendered report showed "none recorded". It now keeps a gap naming the
target's constraint and the broader follow-up. Findings 2–4 go to the rows
that will first consume the values involved.

This audit changed no product code. The reproducer and mutants ran in a
disposable copy of `rewrite/` under `/tmp`. Everything ran offline, with no
inference server, network or private corpus.

## Ledger

| Row | Unit commit | Paths touched (all owned) | Signature | Source / test lines (claimed = measured) |
| --- | --- | --- | --- | --- |
| history | `1fe98d8` | `ceek/src/lib.rs`, `ceek/src/history.rs`, `ceek/tests/history.rs` | `keep_query(&Path, &Snapshot, &str, &Query) -> Result<Journal>`; `update(&Store, &Path) -> Result<Update>`; `Change { flagged, source_changed, answer_changed, state, now }` | +358−10 / +425 |
| identity | `8626d35` | `ceek-records/src/lib.rs`, `ceek-records/src/identity.rs`, `ceek/tests/identity.rs` | `Identity::resolve(&CorpusRef, &Decisions, &Kinds) -> Result<Identity, Refusal>`; `Identity::check_pin(&self, &CorpusRef)` | +792 / +623 |
| gaps | `6fd5510` | `ceek-research/src/lib.rs`, `ceek-research/src/gaps.rs`, `ceek-research/src/replay.rs`, `ceek/tests/gaps.rs` | `next_action(&[CommittedSearch], &[Query], &Budget) -> Result<NextAction, Refusal>`; `Round.followups: Vec<FollowUp>` | +323−17 / +438 |
| retrieval | `e8f97b8` | `ceek-corpus/src/lib.rs`, `ceek-corpus/src/retrieval.rs`, `ceek/tests/retrieval.rs` | `Snapshot::passages(&self) -> Vec<Passage>`; `Snapshot::search(&self, &SearchRequest) -> Result<SearchResult, Refusal>` | +581 / +608 |

Line counts come from `git diff --numstat <c>^ <c>`. Each matches its commit
body. Each row's files are byte-identical at HEAD to its unit commit:
`git diff --stat <c> HEAD -- <paths>` printed nothing for all four.
`git diff --stat 0d8fbe4 HEAD -- rewrite/Cargo.toml rewrite/Cargo.lock
'rewrite/crates/*/Cargo.toml'` printed nothing, so no manifest or lockfile
moved. Each commit body names a failing and a passing command, skipped proof
and the delta.

## Commands run

| Command (from) | Result |
| --- | --- |
| `cargo xtask rewrite` (root) | passed: fmt, clippy, workspace tests and 4 `ceek-research` compile-fail doctests. `local_model` is ignored because it needs a named server. |
| `cargo test --locked --offline --test identity --test history --test gaps --test retrieval` (`rewrite/`) | passed: 9 + 4 + 6 + 7 = 26 tests |
| `cargo check --offline --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (`rewrite/`) | passed. `grep -n "std::\|extern crate std"` over `identity.rs` and `gaps.rs` finds nothing. |
| `cargo test --offline --locked -p ceek --test zz_state` (disposable copy) | passed: 2 tests (`integrated_state_across_one_revision`, `probe_findings`) |
| `cargo clippy --offline --locked -p ceek --test zz_state -- -D warnings` (copy) | passed |
| One mutant at a time, then `cargo test … --test zz_state` (copy) | 6 of 6 caught (table below) |
| `cargo test --offline --locked --workspace --no-fail-fast` with mutants 5 and 6 (copy) | each caught by existing tests outside the gaps row (below) |
| CLI repro of B1 (copy): `cargo run --offline --locked -q -p ceek -- --root $w/a build fixtures/falkirk/recipe.json fixtures/falkirk/source`, then `research $plan $w/run`, `verify-run $w/run/report.json $plan` and `render-verified $w/run/report.json $plan` | build revision `5abbbbd9…`; `verify-run` exit 0; rendered `## Gaps` reads `- none recorded` |
| `diff -r --exclude=target --exclude=zz_state.rs <lane>/rewrite /tmp/state-audit/rewrite` | no output after every mutant was restored |

Setting up the copy: `shutil.copytree` copied `rewrite/` (without `target`),
then `rewrite/target`, into `/tmp/state-audit/rewrite`. The test file
`crates/ceek/tests/zz_state.rs` (403 lines, SHA-256 `60514ce7…82ddc`) was
added there and is reproduced in full at the end of this file. `$plan` is
the reproducer's `plan()` written as JSON: question "What did construction
cost?", targets `{ "field": "tram.cost", "subject": "Wrong subject" }`,
`tram.contract`, `tram.passengers`, `tram.incline`, `tram.conversion`, and
budgets 12 / 12 / 3. (An earlier draft said it was `first.json` with its
first target replaced. That was wrong: `first.json` lists `tram.contract`
first, so the replacement would leave a second, unconstrained `tram.cost`
target. `cmp` shows the plan used both times is the one described here.)

## The integrated reproducer

`integrated_state_across_one_revision` builds the Falkirk fixture as
revision A. At A it keeps the query `tram.cost` in a journal, records
identity rulings, embeds every passage with a toy three-wide encoder and
pauses a constrained research run after round one with `spent() == (5, 2)`.
It then changes `£223,400` to `£224,400` in `act-and-construction.md` and
refreshes to revision B.

| Step | Observed |
| --- | --- |
| 1. Archived receipt | `update` verifies A's receipt against A, moves the kept receipt to B (`£224,400`) and archives A's receipt as `NeedsReview` with `source_changed` and `answer_changed`. A's citation reopens byte-identical from `store.open(A)`. The same span re-pinned to B is refused. |
| 2. Disambiguated speaker | Two subjects named "Amelia Voss". At B, A's decisions are refused as `stale`, and A's resolved set fails `check_pin(B)`. Decisions re-pinned to B resolve: the bare name is `Ambiguous` across both, the alias "Voss of Voss & Stainer" is `Unique`, and `speakers_of("cable-engineer")` names only the engineer. The quote comes from the real fixture text. |
| 3. Semantic hit | Embeddings or a query stamped at A are refused at B with `Refusal::Snapshot`. B's own embeddings give `Hits`, `total_inspected` equals B's passage count, and the top passage contains `£`. Word search finds `224` (`Hits`) and not `223` (`ZeroHits`) at B. With no embeddings, the meaning side is `Absent`. A hit carries IDs and offsets, never a `Citation`. |
| 4. Interrupted gap search | `ceek::resume` after `CURRENT` moved to B finishes at A: `charter.at == A`, `spent() == (6, 5)`. One follow-up `tram.cost` returns `£223,400` at A. `verify_run` passes, and the rendered report names A's revision and `£223,400`, never `£224,400`. |
| 5a. Authority of a follow-up hit | Every claim, including the follow-up's single-origin cost, is `CouldNotJudge`. None is `Passed`. |
| 5b. Authority of a cached finding state | A journal edited to say `Archived` with both change flags false is recomputed at the next `update` to `NeedsReview`, `source_changed`. |
| 5c. Authority of a cached answer | A journal whose archived row value was rewritten to `£1` is refused (`receipt does not match its snapshot`), and the file is left byte-identical. |

### Does any cached result change its evidence authority?

| Cached value | Re-verified before use? | Evidence |
| --- | --- | --- |
| Kept receipt and archived findings (history) | yes, inside `update` | `verify_receipt` re-queries the receipt's own pin and reopens every row. Steps 5b and 5c. Mutants 1 and 2. |
| Follow-up result in a checkpoint (gaps) | yes, inside `resume`, `verify_run` and `render_verified` | `Run::verify` replays follow-ups. Row tests `tampered_follow_up_checkpoint_refuses_resume_without_report` and `replay_rejects_each_follow_up_tamper_and_nested_unknown_fields`. Mutant 5. |
| Single-origin follow-up hit (gaps) | stays a candidate | Step 5a. Mutant 6. |
| Derived word index (retrieval) | rebuilt on every search | `WordIndex::derive` is never stored (`retrieval.rs:482-497`). |
| Embeddings and query vectors (retrieval) | pin-checked on both sides | Step 3. Mutant 3. Hits are not citations. |
| Resolved `Identity` (identity) | **pin only** | `check_pin` checks pins, not content. See finding 3. |
| Journal read without `update` (history) | **no** | `Journal::load` checks shape, not evidence. See finding 4. |

## Negative controls

Each mutant was planted by `python3 -I /tmp/state-audit/mutate.py <copy>
apply <id>`, run, then restored from its saved original. Line numbers refer
to the final `zz_state.rs` below.

| # | Mutant | Planted change | Caught by the reproducer | Also caught by |
| --- | --- | --- | --- | --- |
| 1 | history-refresh | `history.rs`: skip re-deriving archived findings (`iter_mut().take(0)`) | `zz_state.rs:304`, forged `Archived` kept | `history::journal_verifies_old_answers_before_use` |
| 2 | history-verify | `ceek/src/lib.rs` `verify_receipt`: treat any stored answer as matching its pin | `zz_state.rs:311`, forged `£1` accepted | `history::journal_verifies_old_answers_before_use` |
| 3 | retrieval-pin | `retrieval.rs` `validate_stamp`: skip the pin comparison | `zz_state.rs:234`, A's embeddings accepted at B | `retrieval::refuses_pins_on_either_side_and_zero_limit` |
| 4 | identity-stale | `identity.rs` `check_pin` (free fn): never refuse | `zz_state.rs:210`, A's decisions resolve at B | `identity::stale_pins_refuse_decisions_and_resolved_sets` |
| 5 | resume-current | `ceek/src/lib.rs` `resume`: open `store.current()` instead of the charter's pin | `zz_state.rs:275`, resume refused | `cli::local_cli_journeys`, `interrupt::crash_recovery`; **not** `gaps` |
| 6 | audit-independence | `ceek-research/src/lib.rs` `audit`: treat any two supported admissions as independent | `zz_state.rs:294`, single-origin claim `Passed` | `journeys` (2), `replay::rejects_forged_pass`, `report` (3); **not** `gaps` |

Mutants 5 and 6 are covered by the workspace, so they leave no coverage gap.
Still, the gaps row test never resumes after `CURRENT` moves. The
reproducer's step 4 is the only check that exercises a follow-up across a
revision.

## Findings

### B1 (blocking, repaired in `5c12b4e`): a broadened follow-up hit erased the narrower target's gap (finding 1)

**Status: repaired and re-verified.** The director ruled that B1 is a
defect, not intended behaviour. Commit `5c12b4e` made `Run::advance` keep a
gap for a target whose own survey search returned no rows when a broader
follow-up for it did return rows
(`gaps::broadened_gap_text`, `ceek-research/src/lib.rs:226-231`). It
replaced the old assertion at `ceek/tests/gaps.rs:161` with one that
requires that gap, and added a £999 value case. The checks follow
[below](#b1-re-verification-at-5c12b4e). The text from here to that
section describes the defect as found at `c3c9e06`.

`Run::advance` (`ceek-research/src/lib.rs:208-224`) picks the gap text for
target *i* from the latest follow-up with that order. Once a broadened query
returns rows, the target leaves `gaps`, even though no row matches the
subject or value the plan asked for. The rendered report never lists plan
targets or follow-ups, so a reader cannot see that the asked target was
never found.

- Subject case. Target `tram.cost` with subject `Wrong subject` misses. The
  follow-up `tram.cost` returns `Port Falkirk / £223,400`, and `run.gaps`
  then has no `tram.cost` entry. In the CLI repro, `render-verified` prints
  `## Gaps` / `- none recorded`, and `Wrong subject` appears nowhere
  (`zz_state.rs:329-346`).
- Value case. Target `tram.cost = £999` misses. The follow-up returns
  `£223,400`, and again no `tram.cost` gap remains (`zz_state.rs:348-357`).
- The row's own test asserts this behaviour:
  `assert!(!finished.gaps.iter().any(|gap| gap.contains("tram.cost")))`
  (`ceek/tests/gaps.rs:161`).

Why it blocks: AGENTS rule 4 says an absence is reported, never silently
substituted. The charter says every result identifies its scope. Here a
broader query's answer stands in for the constrained one, and the run's only
record of the miss (its gap) disappears. Claims stay honest about their own
subject, and verdicts stay `CouldNotJudge`, so no false `Passed` results. The
damage is to coverage: `estate` and `research` will inherit a run that
reports no gap for a target it never found.

Failing caller: invert `zz_state.rs:336` to
`assert!(run.gaps.iter().any(|g| g.contains("tram.cost") && g.contains("Wrong subject")))`.
It failed at `c3c9e06`.

Smallest correction (ceek-research `lib.rs`, the gaps row's file): when a
target's own survey answer has no rows, keep a gap naming the target and its
constraint even after a broadened follow-up returns rows. For example:
`"tram.cost (subject Wrong subject): SearchedNotFound; broadened tram.cost returned 1 row"`.
Replay recomputes gaps, so `Run::verify` stays consistent. This changes an
existing assertion (`gaps.rs:161`), which is a behaviour change under
AGENTS rule 3. It needs the director's decision. Rendering plan targets and
follow-ups in `report.rs` would add visibility, but it is not required for
the repair.

#### B1 re-verification at `5c12b4e`

All of this ran offline on 2026-12-22. The disposable copy was built new
for this check: `shutil.copytree` copied the lane's `rewrite/` at `5c12b4e`
(without `target`) into `/tmp/state-reverify/rewrite`. The reproducer was
extracted from this file (`sed -n '241,643p' rewrite/audits/state.md` before
this edit; the listing is now lines 328-730) into
`crates/ceek/tests/zz_state.rs`. It is 403 lines, and its SHA-256
`60514ce7…82ddc` matches the listing below.

| Step | Command (from) | Result |
| --- | --- | --- |
| 1. Old reproducer on the repair | `cargo test --offline --locked -p ceek --test zz_state` (copy) | `probe_findings` FAILED at `zz_state.rs:336:5`, `assertion failed: !run.gaps.iter().any(\|g\| g.contains("tram.cost"))`. `integrated_state_across_one_revision` ok. The old "gap is gone" assertion no longer holds. |
| 2. Invert `zz_state.rs:329-357` | Edit shown in the diff below. The run must keep a gap containing `tram.cost` and `Wrong subject`. The rendered `## Gaps` section, with escapes removed, must contain both and not `none recorded`. The value run must keep a gap containing `tram.cost` and `£999`. The result is 415 lines, SHA-256 `1bc69e86…026d4e`. | — |
| 3. Inverted reproducer | `cargo test --offline --locked -p ceek --test zz_state -- --nocapture` (copy) | passed, 2 tests. Printed `F1 gaps section:` / `- tram\.cost subject \"Wrong subject\"\: SearchedNotFound\, 0 unread\; broadened tram\.cost returned 1 row\(s\)` and `F1 value gaps: ["tram.cost value \"£999\": SearchedNotFound, 0 unread; broadened tram.cost returned 1 row(s)"]`. |
| 4. Lint the inverted file | `cargo clippy --offline --locked -p ceek --test zz_state -- -D warnings`; `cargo fmt --check -- crates/ceek/tests/zz_state.rs` (copy) | both clean |
| 5. Negative control | In the copy, `sed` changed `} else if answer.rows.is_empty()` to `} else if false && answer.rows.is_empty()` at `ceek-research/src/lib.rs:226`, then step 3 ran again | `probe_findings` FAILED at `zz_state.rs:336:5` (`assertion failed: run.gaps.iter().any(\|g\| …`). Then restored. |
| 6. Copy matches the lane | `diff -r --exclude=target --exclude=zz_state.rs <lane>/rewrite /tmp/state-reverify/rewrite` | no output |
| 7. CLI repro | From the copy, with `W=/tmp/state-reverify/cli` and `$plan` = `$W/plan.json` (`cmp` with the first run's plan: identical): `cargo run --offline --locked -q -p ceek -- --root $W/a build fixtures/falkirk/recipe.json fixtures/falkirk/source`, then `research $plan $W/run`, `verify-run $W/run/report.json $plan`, `render-verified $W/run/report.json $plan` | build revision `5abbbbd9…`, exit 0. research exit 0. Its `gaps` is `["tram.cost subject \"Wrong subject\": SearchedNotFound, 0 unread; broadened tram.cost returned 1 row(s)"]`. Round 2's follow-up `tram.cost` returned `£223,400`, and every claim is `CouldNotJudge`. verify-run exit 0. render-verified exit 0. Its `## Gaps` reads `- tram\.cost subject \"Wrong subject\"\: SearchedNotFound\, 0 unread\; broadened tram\.cost returned 1 row\(s\)`. `grep -c "Wrong subject"` printed 1 and `grep -c "none recorded"` printed 0. |
| 8. Four row tests | `cargo test --locked --offline --test identity --test history --test gaps --test retrieval` (lane `rewrite/`) | passed: gaps 6, history 4, identity 9, retrieval 7 (26) |
| 9. Wasm | `cargo check --offline --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (lane `rewrite/`) | passed. `grep -n "std::\|extern crate std"` over `identity.rs` and `gaps.rs` exits 1 (no match). |
| 10. Offline checks | `cargo xtask rewrite` (lane root) | `passed` |

Diff applied to the listing below for step 2:

```diff
@@ -326,18 +326,25 @@
-    // Finding 1: the constrained target (subject "Wrong subject") was never
-    // matched, but once the broadened follow-up hits, the run records no gap
-    // for it and the rendered report lists none.
+    // Finding 1 (repaired in 5c12b4e): the constrained target (subject
+    // "Wrong subject") was never matched; after the broadened follow-up hits,
+    // the run keeps a gap naming it and the rendered report lists that gap.
@@
-    assert!(!run.gaps.iter().any(|g| g.contains("tram.cost")));
+    assert!(
+        run.gaps
+            .iter()
+            .any(|g| g.contains("tram.cost") && g.contains("Wrong subject"))
+    );
     let report = ceek::render_verified(&store, &run, &plan()).unwrap();
-    assert!(!report.contains("Wrong subject"));
@@
     println!("F1 gaps section:{gaps}");
+    // The renderer backslash-escapes ASCII punctuation.
+    let plain = gaps.replace('\\', "");
+    assert!(plain.contains("tram.cost") && plain.contains("Wrong subject"));
+    assert!(!plain.contains("none recorded"));
@@
     assert!(run.claims.iter().any(|c| c.row.fact.value == "£223,400"));
-    assert!(!run.gaps.iter().any(|g| g.contains("tram.cost")));
+    assert!(
+        run.gaps
+            .iter()
+            .any(|g| g.contains("tram.cost") && g.contains("£999"))
+    );
+    println!("F1 value gaps: {:?}", run.gaps);
```

The listing at the end of this file is kept as the original (`60514ce7…`)
so that the line references in the mutant table and findings 2–4 stay
exact. Apply this diff to get the reproducer that now passes. Claims and
verdicts did not change: claim subjects are all `Port Falkirk`, and none is
`Passed`. The only observable change is the kept gap. That means B1's
coverage damage is gone, and its "no false `Passed`" property still holds.

### 2 (non-blocking, route to `graph`): quote locators are never checked against the pinned text

`EvidenceLocator::validate` (`ceek-records/src/identity.rs:120-148`) checks
that `end - start` equals the quote's character count. Nothing compares the
quote with the document. A speaker ruling quoting "Nobody of the cable
section was Amelia Voss X", text not in the fixture, resolves
(`zz_state.rs:385-391`). The resolver is pure and has no read port, so this
is within the row's contract. The `graph` row admits decisions "through the
reader and persist[s] their exact sources", so it must reopen each
`QuoteLocator` at its pin before admission. Smallest missing test: in
`ceek/tests/graph.rs`, a decision whose quote differs from the pinned span is
refused.

### 3 (non-blocking, route to `graph`): a cached `Identity` is trusted on its pin alone

`Identity` derives `Deserialize`. `check_pin` (`identity.rs:696-728`) checks
only pins. A serialized set edited so a speaker names the unbound
`person:nobody` passes `check_pin`, and `speakers_of` returns that subject
(`zz_state.rs:395-399`). The same decisions passed to `resolve` are refused
(`zz_state.rs:400-402`). No caller loads a stored `Identity` yet. When
`graph` persists rulings, it should store `Decisions` and call `resolve`
again on reopen, or add an `Identity::verify(&Decisions, &Kinds)` that
compares. Smallest missing test: a persisted identity with an edited standing
decision is refused on reinstall.

### 4 (non-blocking, route to `dispatch`): a journal read without `update` trusts its stored states

`Journal::load` (`ceek/src/history.rs:77-136`) validates names, queries and
duplicates, but not evidence. A finding edited from `NeedsReview` to
`Archived` loads unchanged (`zz_state.rs:359-381`). `update` recomputes it
(step 5b). Today only `update` reads the journal. The `dispatch` row routes
"kept queries, archive inspection and full refresh through the same
handlers". Archive inspection must therefore verify each finding (through
`compare_with`) before reporting its state, not print `Journal::load` output.
Smallest missing test: in `ceek/tests/dispatch.rs`, inspecting an edited
journal reports the recomputed state or refuses.

## Boundaries

- **Encoder identity is a label.** `EmbeddingStamp.encoder` is a free string.
  Two different encoders with the same name and width cannot be told apart.
  This is the same limit the README states for model IDs.
  `refuses_wrong_same_width_encoder_and_missing_stamp_fields` covers only
  different names.
- **`Hits` means ranked, not relevant.** Without `min_score`, every passage
  with a finite cosine is a meaning hit, including negative scores. Callers
  that want a relevance cut must set `min_score`. The absent, skipped and
  zero-hit states stay distinct, which is what `case.portability` asks.
- **Case verdicts.** This audit checks row contracts and how they compose.
  It writes no receipt under `quality/rewrite/proofs/`, and it closes no
  acceptance case. `case.reader`, `case.mail`, `case.sep` and `case.llama`
  still need the `graph`, `align` and data rows. `case.revision` and
  `case.reuse` still need their offline reviewers on the pin.
- **Not run.** `local_model` (needs a named server). No CLI path exists yet
  for identity, kept queries or retrieval, so those were exercised through
  the library only.

## Scope and delta

The audit commit (`5f88761`) added only `rewrite/audits/state.md`: source
+0, tests +0. The repair (`5c12b4e`) is the director's commit. The
re-verification commit edits only this file: source +0, tests +0. The
reproducer and mutant script live outside the tree. They are reproduced
below so the next reader can rerun them.

<details>
<summary>Mutant script <code>/tmp/state-audit/mutate.py</code> (ids and replacements)</summary>

| id | file | find | replace |
| --- | --- | --- | --- |
| history-refresh | `crates/ceek/src/history.rs` | `    for finding in &mut journal.findings {` | `    for finding in journal.findings.iter_mut().take(0) {` |
| history-verify | `crates/ceek/src/lib.rs` | `before.query(&receipt.query)? == receipt.answer,` | `{ let _ = before.query(&receipt.query)?; true },` |
| retrieval-pin | `crates/ceek-corpus/src/retrieval.rs` | `    if &stamp.pin != pin {` | `    if false && &stamp.pin != pin {` |
| identity-stale | `crates/ceek-records/src/identity.rs` | `    if decision_at != at {` | `    if false && decision_at != at {` |
| resume-current | `crates/ceek/src/lib.rs` | `    let snapshot = store.open(&run.charter.at)?;` (in `resume`) | `    let snapshot = store.current()?;` |
| audit-independence | `crates/ceek-research/src/lib.rs` | `.any(\|b\| a.origin != b.origin && a.text_hash != b.text_hash)` | `.any(\|_\| true)` |

Each find string matched exactly once.

</details>

<details>
<summary>Reproducer <code>crates/ceek/tests/zz_state.rs</code> (place in a disposable copy of <code>rewrite/</code>)</summary>

```rust
//! REVIEW-audit-state integrated reproducer. Disposable copy only.
//!
//! One Falkirk corpus is revised by a word edit. Across that revision the
//! audit exercises an archived receipt (history), a disambiguated speaker
//! (identity), a semantic hit (retrieval) and an interrupted gap search
//! (gaps), then checks that no cached value changes its evidence authority.
use ceek::history::{Journal, State, keep_query, update};
use ceek_corpus::retrieval::{
    EmbeddingStamp, Embeddings, Normalization, PassageEmbedding, RetrievalState, SearchRequest,
    VectorQuery,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_records::{
    AliasDecision, Decisions, EntityDecision, EvidenceLocator, Identity, Kinds, NameResolution,
    QuoteLocator, SpeakerDecision,
};
use ceek_research::{Plan, Verdict};
use corpus_protocol::{CorpusRef, Document, Query, Read, Refusal};
use std::{fs, path::PathBuf};

fn inputs() -> (Recipe, Vec<Document>) {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk");
    let recipe = Recipe::load(&fixture.join("recipe.json")).unwrap();
    let docs = recipe.sources(&fixture.join("source")).unwrap();
    (recipe, docs)
}

fn plan() -> Plan {
    Plan {
        question: "What did construction cost?".into(),
        targets: vec![
            Query {
                field: "tram.cost".into(),
                subject: Some("Wrong subject".into()),
                value: None,
            },
            Query::field("tram.contract"),
            Query::field("tram.passengers"),
            Query::field("tram.incline"),
            Query::field("tram.conversion"),
        ],
        searches: 12,
        fetches: 12,
        rounds: 3,
    }
}

/// A toy, deterministic "encoder": pound signs, digits and a bias term.
fn toy(text: &str) -> Vec<f32> {
    let pounds = text.chars().filter(|c| *c == '£').count() as f32;
    let digits = text.chars().filter(|c| c.is_ascii_digit()).count() as f32;
    vec![pounds, digits / 10.0, 0.1]
}

fn embeddings(s: &Snapshot, pin: &CorpusRef) -> Embeddings {
    Embeddings {
        stamp: stamp(pin),
        vectors: s
            .passages()
            .into_iter()
            .map(|p| PassageEmbedding {
                vector: toy(&p.text),
                document_id: p.document_id,
                passage_id: p.passage_id,
            })
            .collect(),
    }
}

fn stamp(pin: &CorpusRef) -> EmbeddingStamp {
    EmbeddingStamp {
        encoder: "audit-toy-3".into(),
        normalization: Normalization::None,
        dimension: 3,
        pin: pin.clone(),
    }
}

fn meaning(s: &Snapshot, corpus_pin: &CorpusRef, query_pin: &CorpusRef) -> SearchRequest {
    SearchRequest {
        words: Some("council cost".into()),
        meaning: Some(VectorQuery {
            stamp: stamp(query_pin),
            vector: vec![1.0, 0.0, 0.0],
            min_score: Some(0.5),
        }),
        embeddings: Some(embeddings(s, corpus_pin)),
        limit: 3,
    }
}

fn kinds() -> Kinds {
    Kinds {
        subjects: ["person".to_owned()].into_iter().collect(),
        relations: Default::default(),
        single_valued: Default::default(),
    }
}

fn quote_in(s: &Snapshot, doc: &str, text: &str) -> EvidenceLocator {
    let d = s.documents().iter().find(|d| d.id == doc).unwrap();
    let byte = d.text.find(text).unwrap();
    let start = d.text[..byte].chars().count();
    EvidenceLocator::Quote(QuoteLocator {
        document: doc.into(),
        start,
        end: start + text.chars().count(),
        quote: text.into(),
    })
}

fn decisions(s: &Snapshot, at: &CorpusRef) -> Decisions {
    let ent = |id: &str, subject: &str| EntityDecision {
        at: at.clone(),
        id: id.into(),
        subject: subject.into(),
        kind: "person".into(),
        name: "Amelia Voss".into(),
        supersedes: None,
    };
    Decisions {
        entities: vec![
            ent("e-eng", "person:voss-engineer"),
            ent("e-other", "person:voss-other"),
        ],
        aliases: vec![AliasDecision {
            at: at.clone(),
            id: "a-eng".into(),
            subject: "person:voss-engineer".into(),
            alias: "Voss of Voss & Stainer".into(),
            supersedes: None,
        }],
        speakers: vec![SpeakerDecision {
            at: at.clone(),
            id: "s-eng".into(),
            subject: "person:voss-engineer".into(),
            statement: "cable-engineer".into(),
            evidence: quote_in(
                s,
                "cable-haulage-section.md",
                "The engineer of the cable section was Amelia Voss",
            ),
            supersedes: None,
        }],
        ..Default::default()
    }
}

#[test]
fn integrated_state_across_one_revision() {
    let (recipe, docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"));
    let journal_path = dir.path().join("journal.json");
    let run_dir = dir.path().join("run");
    let q = Query::field("tram.cost");

    // Revision A: keep a query, record rulings, index meaning, pause research.
    let a = store.build(&recipe, docs.clone()).unwrap();
    let at_a = a.reference().clone();
    keep_query(&journal_path, &a, "cost", &q).unwrap();
    let receipt_a = ceek::keep(&a, &q).unwrap();
    let old_pin = receipt_a.answer.rows[0].cite.clone();
    let old_bytes = a.reopen(&old_pin).unwrap();
    let decisions_a = decisions(&a, &at_a);
    let identity_a = Identity::resolve(&at_a, &decisions_a, &kinds()).unwrap();
    let paused = ceek::start(&a, &run_dir, plan(), true).unwrap();
    assert_eq!(paused.rounds.len(), 1);
    assert!(!paused.finished);
    assert_eq!(paused.spent(), (5, 2));
    let hits_a = a.search(&meaning(&a, &at_a, &at_a)).unwrap();
    assert_eq!(hits_a.pin, at_a);
    assert_eq!(hits_a.meaning.state, RetrievalState::Hits);

    // Revision B: one word changes in the cited document.
    let mut edited = docs.clone();
    let doc = edited
        .iter_mut()
        .find(|d| d.id == old_pin.document)
        .unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    let b = store.refresh(&recipe, edited).unwrap();
    let at_b = b.reference().clone();
    assert_ne!(at_a, at_b);

    // 1. Archived receipt: the old answer is verified at A, archived as
    //    needs-review, and its exact bytes still reopen at A.
    let up = update(&store, &journal_path).unwrap();
    assert!(up.changed);
    assert_eq!(up.at, at_b);
    assert_eq!(
        up.journal.kept[0].receipt.answer.rows[0].fact.value,
        "£224,400"
    );
    assert_eq!(up.journal.findings.len(), 1);
    let finding = &up.journal.findings[0];
    assert_eq!(finding.receipt, receipt_a);
    assert_eq!(finding.state, State::NeedsReview);
    assert!(finding.source_changed && finding.answer_changed);
    assert_eq!(
        store.open(&at_a).unwrap().reopen(&old_pin).unwrap(),
        old_bytes
    );
    let mut moved = old_pin.clone();
    moved.at = at_b.clone();
    assert!(b.reopen(&moved).is_err(), "old span must not reopen at B");

    // 2. Disambiguated speaker: A's rulings are stale at B; re-pinned rulings
    //    keep the two homonyms apart and the speaker on the engineer.
    assert!(matches!(
        Identity::resolve(&at_b, &decisions_a, &kinds()),
        Err(Refusal::Invalid(m)) if m.contains("stale")
    ));
    assert!(identity_a.check_pin(&at_b).is_err());
    let identity_b = Identity::resolve(&at_b, &decisions(&b, &at_b), &kinds()).unwrap();
    assert_eq!(
        identity_b.resolve_name("Amelia Voss"),
        NameResolution::Ambiguous(vec![
            "person:voss-engineer".into(),
            "person:voss-other".into()
        ])
    );
    assert_eq!(
        identity_b.resolve_name("Voss of Voss & Stainer"),
        NameResolution::Unique("person:voss-engineer".into())
    );
    assert_eq!(
        identity_b.speakers_of("cable-engineer"),
        ["person:voss-engineer"]
    );

    // 3. Semantic hit: A's embeddings and a query stamped at A refuse at B;
    //    B's own embeddings return candidate passages, never a citation.
    assert!(matches!(
        b.search(&meaning(&b, &at_a, &at_b)),
        Err(Refusal::Snapshot)
    ));
    assert!(matches!(
        b.search(&meaning(&b, &at_b, &at_a)),
        Err(Refusal::Snapshot)
    ));
    let hits_b = b.search(&meaning(&b, &at_b, &at_b)).unwrap();
    assert_eq!(hits_b.pin, at_b);
    assert_eq!(hits_b.meaning.state, RetrievalState::Hits);
    assert_eq!(hits_b.word.state, RetrievalState::Hits);
    assert_eq!(hits_b.meaning.total_inspected, b.passages().len());
    let top = &hits_b.meaning.hits[0];
    let passage = b
        .passages()
        .into_iter()
        .find(|p| p.passage_id == top.passage_id)
        .unwrap();
    assert!(passage.text.contains('£'));
    let words_224 = b
        .search(&SearchRequest {
            words: Some("224".into()),
            meaning: None,
            embeddings: None,
            limit: 3,
        })
        .unwrap();
    assert_eq!(words_224.word.state, RetrievalState::Hits);
    assert_eq!(words_224.meaning.state, RetrievalState::Absent);
    let words_223_b = b
        .search(&SearchRequest {
            words: Some("223".into()),
            meaning: None,
            embeddings: None,
            limit: 3,
        })
        .unwrap();
    assert_eq!(words_223_b.word.state, RetrievalState::ZeroHits);

    // 4. Interrupted gap search: resume after CURRENT moved stays at A.
    let resumed = ceek::resume(&store, &run_dir, Some(&plan())).unwrap();
    assert!(resumed.finished);
    assert_eq!(resumed.charter.at, at_a);
    assert_eq!(resumed.spent(), (6, 5));
    let followups: Vec<_> = resumed.rounds.iter().flat_map(|r| &r.followups).collect();
    assert_eq!(followups.len(), 1);
    assert_eq!(followups[0].query, Query::field("tram.cost"));
    assert_eq!(followups[0].result.at, at_a);
    assert_eq!(followups[0].result.rows[0].fact.value, "£223,400");
    ceek::verify_run(&store, &resumed, &plan()).unwrap();
    let report = ceek::render_verified(&store, &resumed, &plan()).unwrap();
    assert!(report.contains(&at_a.revision));
    // The renderer backslash-escapes ASCII punctuation.
    assert!(report.contains("£223\\,400"));
    assert!(!report.contains("£224\\,400"));

    // 5. No cached value changes authority.
    // 5a. A single-origin follow-up hit stays CouldNotJudge, never Passed.
    for claim in &resumed.claims {
        assert_ne!(claim.verdict, Verdict::Passed, "{:?}", claim.row.fact);
    }
    // 5b. A journal edited to call the stale finding "archived" is recomputed
    //     from evidence at the next update, not trusted.
    let mut forged: Journal = Journal::load(&journal_path).unwrap();
    forged.findings[0].state = State::Archived;
    forged.findings[0].source_changed = false;
    forged.findings[0].answer_changed = false;
    fs::write(&journal_path, serde_json::to_vec_pretty(&forged).unwrap()).unwrap();
    let again = update(&store, &journal_path).unwrap();
    assert_eq!(again.journal.findings[0].state, State::NeedsReview);
    assert!(again.journal.findings[0].source_changed);
    // 5c. A journal whose archived answer was rewritten is refused.
    let mut forged = Journal::load(&journal_path).unwrap();
    forged.findings[0].receipt.answer.rows[0].fact.value = "£1".into();
    let before = serde_json::to_vec_pretty(&forged).unwrap();
    fs::write(&journal_path, &before).unwrap();
    let err = update(&store, &journal_path).unwrap_err();
    assert!(format!("{err:#}").contains("receipt does not match its snapshot"));
    assert_eq!(fs::read(&journal_path).unwrap(), before);
}

/// Observations recorded as findings in rewrite/audits/state.md. Each
/// assertion here pins the CURRENT behaviour the audit reports.
#[test]
fn probe_findings() {
    let (recipe, docs) = inputs();
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("store"));
    let a = store.build(&recipe, docs).unwrap();
    let at = a.reference().clone();

    // Finding 1: the constrained target (subject "Wrong subject") was never
    // matched, but once the broadened follow-up hits, the run records no gap
    // for it and the rendered report lists none.
    let run = ceek::start(&a, &dir.path().join("run"), plan(), false).unwrap();
    assert!(run.finished);
    assert!(
        run.claims
            .iter()
            .all(|c| c.row.fact.subject == "Port Falkirk")
    );
    assert!(!run.gaps.iter().any(|g| g.contains("tram.cost")));
    let report = ceek::render_verified(&store, &run, &plan()).unwrap();
    assert!(!report.contains("Wrong subject"));
    let gaps = report
        .split("## Gaps")
        .nth(1)
        .unwrap()
        .split("## Claims")
        .next()
        .unwrap();
    println!("F1 gaps section:{gaps}");
    // The same holds for a value-constrained target that no row states.
    let mut by_value = plan();
    by_value.targets[0] = Query {
        field: "tram.cost".into(),
        subject: None,
        value: Some("£999".into()),
    };
    let run = ceek::start(&a, &dir.path().join("run-value"), by_value, false).unwrap();
    assert!(run.rounds.iter().any(|r| !r.followups.is_empty()));
    assert!(run.claims.iter().any(|c| c.row.fact.value == "£223,400"));
    assert!(!run.gaps.iter().any(|g| g.contains("tram.cost")));

    // Finding 4: Journal::load accepts a finding whose stored state was
    // edited; only update() recomputes it from evidence.
    let path = dir.path().join("journal.json");
    keep_query(&path, &a, "cost", &Query::field("tram.cost")).unwrap();
    let (recipe, docs) = inputs();
    let mut edited = docs.clone();
    let doc = edited
        .iter_mut()
        .find(|d| d.id == "act-and-construction.md")
        .unwrap();
    doc.text = doc.text.replace("£223,400", "£224,400");
    store.refresh(&recipe, edited).unwrap();
    update(&store, &path).unwrap();
    let mut j = Journal::load(&path).unwrap();
    assert_eq!(j.findings[0].state, State::NeedsReview);
    j.findings[0].state = State::Archived;
    j.findings[0].source_changed = false;
    j.findings[0].answer_changed = false;
    fs::write(&path, serde_json::to_vec_pretty(&j).unwrap()).unwrap();
    assert_eq!(
        Journal::load(&path).unwrap().findings[0].state,
        State::Archived
    );

    // Finding 2: a quote locator whose text is not in the pinned document
    // resolves; the pure resolver checks span length only.
    let mut d = decisions(&a, &at);
    if let EvidenceLocator::Quote(q) = &mut d.speakers[0].evidence {
        q.quote = "Nobody of the cable section was Amelia Voss X".into();
        q.end = q.start + q.quote.chars().count();
    }
    let forged = Identity::resolve(&at, &d, &kinds()).unwrap();
    assert_eq!(forged.speakers.len(), 1);

    // Finding 3: a cached Identity edited to name an unbound speaker passes
    // check_pin; only re-resolving the decisions refuses it.
    let ok = Identity::resolve(&at, &decisions(&a, &at), &kinds()).unwrap();
    let mut cached: Identity = serde_json::from_value(serde_json::to_value(&ok).unwrap()).unwrap();
    cached.speakers[0].subject = "person:nobody".into();
    assert!(cached.check_pin(&at).is_ok());
    assert_eq!(cached.speakers_of("cable-engineer"), ["person:nobody"]);
    let mut d = decisions(&a, &at);
    d.speakers[0].subject = "person:nobody".into();
    assert!(Identity::resolve(&at, &d, &kinds()).is_err());
}
```

</details>
