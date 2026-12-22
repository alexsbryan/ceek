# Architecture boundary audit (REVIEW-boundaries)

Tested revision: `0a9d0d00366c1974bd4158bcb3003375b94ddbeb`, the lane HEAD before this commit. The bar is item 1 under "Architecture and release" in [DONE.md](../../quality/rewrite/DONE.md). The receipt is [architecture.toml](../../quality/rewrite/proofs/architecture.toml).

**Verdict: failed.** The cores, dependency graph, publication and reinstall paths hold. The host still resumes and reuses a forged checkpoint with a recomputed checksum. The pending `wire` row owns this fix. It is long-standing, not a regression. This baseline review grants no release sign-off.

Everything ran offline with no inference server and no downloads. No product source changed. Scratch work lived in a temporary directory outside the tree.

## Commands

From the repository root:

```sh
cargo xtask rewrite        # passed: fmt, clippy -D warnings, 33 tests + 4 doc tests; local_model ignored
```

From `rewrite/`:

```sh
cargo check --offline --locked --target wasm32-unknown-unknown \
  -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research      # passed
cargo tree --offline --locked --target wasm32-unknown-unknown -e normal \
  -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research
cargo tree --offline --locked -i ceek-corpus -e normal     # only ceek
cargo tree --offline --locked -i ceek-research -e normal   # only ceek
grep '^source = ' Cargo.lock | sort | uniq -c             # 137 crates.io entries, nothing else
cargo test --offline --locked -p ceek --test boundaries --test replay --test interrupt \
  --test journeys --test package --test cli --test jsonl   # 25 passed
```

CLI receipt, with `c="cargo run --offline --locked -q -p ceek --"` run from `rewrite/` and `work=$(mktemp -d)`:

```sh
$c --root $work/a build fixtures/falkirk/recipe.json fixtures/falkirk/source   # revision 5abbbbd9…
$c --root $work/a research fixtures/falkirk/first.json $work/p --step
$c --root $work/a research fixtures/falkirk/first.json $work/q --step
# q: change the quote, keep the old checksum
jq '.run.rounds[0].fetches[0].quote = "not the recorded passage"' $work/q/checkpoint.json > q.json
jq . q.json > $work/q/checkpoint.json
$c --root $work/a resume $work/q --plan fixtures/falkirk/first.json   # exit 1: unsupported or damaged checkpoint
# p: same change, recomputed checksum
jq '.run.rounds[0].fetches[0].quote = "not the recorded passage"' $work/p/checkpoint.json > stale.json
jq -j -c .run stale.json | sha256sum                                   # 33e058f1…
jq '.checksum = "<that digest>"' stale.json > $work/p/checkpoint.json
$c --root $work/a resume $work/p --plan fixtures/falkirk/first.json   # exit 0, report.json written
$c --root $work/a reuse $work/p $work/saved                           # exit 0, revision 29ee853d…
$c --root $work/a pack $work/pkg > ref.json
jq '.revision = "000…0"' ref.json > badref.json
$c --root $work/clean install $work/pkg badref.json                    # exit 1: wrong snapshot; no CURRENT
$c --root $work/clean install $work/pkg ref.json                       # revision 5abbbbd9…
$c --root $work/clean ask tram.cost                                    # £223,400, act-and-construction.md
jq '.answer.rows[0].cite' ask.json > pin.json
$c --root $work/clean read pin.json   # "final construction cost to the council was therefore £223,400"
```

Tamper control. `quality/rewrite/checkpoint_guard.rs` was copied into a scratch crate with path dependencies on `rewrite/crates/{ceek,ceek-corpus,ceek-research}` and run with `cargo test --offline --test checkpoint_guard`. Only the fixture path line differed (`diff` shows line 19 only).

Boundary probe. A scratch crate `#![no_std] extern crate alloc; extern crate std;` with `std::fs::read("CURRENT")` was checked using `cargo check --offline --target wasm32-unknown-unknown`.

## Findings by clause

| # | Clause | Result | Evidence | Smallest missing test |
| --- | --- | --- | --- | --- |
| 1 | Four cores `no_std` + alloc, Wasm check | passed, with a gap | The Wasm check finished. Each core `lib.rs` has `#![no_std]` and `extern crate alloc`. A grep finds no `extern crate std` or `std::` in any core. `cores_keep_std_out` passed. | See finding 3 |
| 2 | No concrete store, model, filesystem, service or legacy runtime dependency | passed | The core graph holds only `corpus-protocol`, `serde` (no `std` feature), `serde_core`, `serde_derive` and `thiserror`. All lock entries come from crates.io. No old-engine crate appears. Every path dependency is under `rewrite/crates`. | Watch `workspace_edges` fail on a planted edge (not done; it needs a source and lock edit) |
| 3 | Only the host composes corpus and research | passed | `cargo tree -i` lists `ceek` as the sole dependent of each. `workspace_edges` passed. | — |
| 4 | Pinned reads | passed | `Store::open(&CorpusRef)` loads a named revision. `journeys::revision` and `interrupt::crash_recovery` reopen old pins after `CURRENT` moves. | — |
| 5 | Atomic single-writer publication | passed | `writer.lock` with `try_lock`. Staging, verify, rename, index, then atomic `CURRENT`. `crash_recovery` kills a child at five points, sees `busy` and the previous answer until `Published`. A refused install leaves no `CURRENT`. | — |
| 6 | Deterministic replay without double spending | **failed** | See finding 1 | `checkpoint_guard` in `rewrite/crates/ceek/tests` |
| 7 | Model-free reopening after reinstall | passed for pattern-read corpora | CLI install, ask and read with no reader flags. The `jsonl` and `journeys::reader` reinstall tests. `package` verifies model packages without a reader. Live model reopen (`local_model`) was not run: it needs a server. | — |
| 8 | A failing boundary or tamper control | present | Refusals: stale checksum, wrong reference, damaged layers, wrong pins, and six `replay` rejections. The decisive tamper control, a recomputed checksum, fails (clause 6). | — |
| 9 | Delivered commands reach the rewrite, no fallback | passed | `main.rs` sends all 11 subcommands to `ceek`, `ceek_corpus` and `ceek_evidence`. No source spawns a process or reads an environment variable. The model adapter uses only `127.0.0.1`, with proxies and redirects off. | Release scope: which binary ships is the release check's job |

### 1. Resume and reuse accept a forged checkpoint (failed)

`ceek::resume` and `ceek::reuse` (`rewrite/crates/ceek/src/lib.rs`, `load` at line 56) accept any checkpoint whose `checksum` equals an unkeyed SHA-256 of the run's JSON. Anyone who edits the run can recompute that checksum. `Run::verify` (`ceek-research/src/replay.rs`) rebuilds the rounds from the pinned port, and its `rejects_fabricated_quote` test passes. Even so, `grep -rn verify rewrite/crates/ceek/src` finds no caller.

- `checkpoint_guard`: `paused_checkpoint_must_replay` failed with "resume accepted inconsistent evidence". `finished_checkpoint_must_replay` failed with "reuse accepted inconsistent evidence".
- CLI: `resume` of the forged run exited 0. It wrote `report.json` with `finished: true`, 3 rounds and round 1's first quote "not the recorded passage", text found in no fixture (`grep -rl` over `fixtures/` found nothing). `reuse` then exited 0 and published `saved-b4c87c7f…`. Reuse checks origin and fact only, never the quote.

REVIEW-spikes recorded the same gap in [reuse.toml](../../quality/rewrite/proofs/reuse.toml), where a forged fact yielded a `Passed` claim. Honest checkpoints do replay without double spending: a killed run resumed equals an uninterrupted control, and `spent() == (5, 5)`. Nothing checks that, though, so the clause fails.

Correction, already queued as the `wire` row: `git mv quality/rewrite/checkpoint_guard.rs rewrite/crates/ceek/tests/checkpoint_guard.rs`, watch it fail, then have `resume` and `reuse` call `Run::verify` against `Local(&snapshot)` before writing.

### 2. Wire is the open blocker

The `wire` row depends on `REVIEW-audit-breadth-1`, which has not landed. This audit changes no product code and leaves that ordering alone.

### 3. The Wasm check cannot see `extern crate std` (could not judge)

`wasm32-unknown-unknown` ships a standard library. The probe crate kept the `#![no_std]` line, imported std and called `std::fs::read`, and `cargo check` on that target still passed. `cores_keep_std_out` checks only that the `#![no_std]` line exists and that no dependency enables a `std` feature. A core could therefore regain filesystem access while every current check passes. The cores are clean today by grep, not by a control. Smallest missing test: `boundaries.rs` refuses `extern crate std` in the four core sources and is watched failing on a planted line. A check on a target with no std, such as `wasm32v1-none`, would also work, but it needs a target install, which this audit did not do.

## Scope and delta

This commit touches no source or tests. It adds `quality/rewrite/proofs/architecture.toml` and this file. The receipt counts toward the architecture check only at the tested revision. The release check remains unrun.
