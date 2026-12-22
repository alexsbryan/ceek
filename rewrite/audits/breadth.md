# Audit: the four breadth contracts (REVIEW-audit-breadth-1)

Audited at lane commit `872c9ca` on 2026-12-21. The audit covers the four
unit commits in `ralph/next/ceek-breadth/STATE.md`. Paths are relative to
`rewrite/crates/` unless they start at the repository root.

**Verdict: one blocking defect (B1, findings 1 and 2) in the JSONL unit.**
`select`, `replay` and `package` meet their contracts. JSONL needs a repair
before this review closes. The other findings are non-blocking and are
routed to the rows that own the code involved.

## Ledger

| Row | Unit commit | Paths touched (all owned) | Signature | Source / test lines (claimed = measured) | Negative control watched by this audit |
| --- | --- | --- | --- | --- | --- |
| jsonl | `70c2c88` | `ceek-corpus/src/recipe.rs`, `ceek/tests/jsonl.rs` | `Recipe::sources(&self, &Path) -> anyhow::Result<Vec<Document>>` now accepts one `.jsonl` file | +79 / +169 | 2 of 2 mutants caught |
| select | `c0b7dcf` | `ceek-records/src/lib.rs`, `ceek-records/src/select.rs`, `ceek/tests/select.rs` | `select(&[Document], &BTreeMap<String, String>, Option<&str>, usize) -> Result<Selection, Refusal>`; `Selection { pub total: usize, pub ids: Vec<String> }` | +74 / +146 | 2 of 2 mutants caught |
| replay | `f457780` | `ceek-research/src/lib.rs`, `ceek-research/src/replay.rs`, `ceek/tests/replay.rs` | `Run::verify(&self, &impl ResearchPort, &Plan) -> Result<(), Refusal>` | +52 / +159 | 2 of 2 mutants caught |
| package | `071a25a` | `ceek-corpus/src/store.rs`, `ceek-corpus/src/layers.rs`, `ceek/tests/package.rs` | `Store::verify_package(&Path, &CorpusRef) -> anyhow::Result<()>` (associated fn, no root, no lock) | +12 / +327 | 2 of 2 mutants caught |

Line counts come from `git diff --numstat <c>^ <c>`, which matches each
commit body. None of the commits touched a manifest or lockfile:
`git diff --stat df2a550 HEAD -- rewrite/Cargo.toml rewrite/Cargo.lock
rewrite/crates/*/Cargo.toml` printed nothing. All eleven unit files are
byte-identical at HEAD to their unit commits; `git diff <c> HEAD --stat` over
each row's paths printed nothing. Each commit body records a failing command,
a passing command, skipped proof and the line delta.

## Commands run

| Command (from) | Result |
| --- | --- |
| `cargo test --locked --test jsonl --test select --test replay --test package` (`rewrite/`) | passed: 2 + 5 + 6 + 4 = 17 tests |
| `cargo check --locked --offline --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (`rewrite/`) | passed. The no_std boundary holds. `select.rs` and `replay.rs` name no `std::` path. |
| `cargo xtask rewrite` (root) | passed: fmt, clippy and workspace tests. `local_model` is ignored because it needs a named local model server. The 3 `ceek-research` compile-fail doctests passed, including the new `Run::verify` boundary doctest. |
| Mutation round 1 with `--no-fail-fast` (`rewrite/`) | every mutant failed its suite (listed below) |
| Mutation round 2 with `--no-fail-fast` (`rewrite/`) | every mutant failed its suite (listed below) |
| Probe `zz_audit_probe` (`rewrite/`, see B1) | reproduced findings 1–3 |

Mutants were edited in place, run, and then restored with `git checkout --`.
The tree was clean before `cargo xtask rewrite`.

| Mutant | Planted change | Caught by |
| --- | --- | --- |
| select-1 | compute `total` after `truncate(limit)` | `ten_ids_returned_from_ninety_three_matches_with_total_counted_first` |
| select-2 | disable the duplicate-ID refusal | `refuses_duplicate_ids_unknown_keys_empty_literals_and_zero_limits` |
| replay-1 | drop the final whole-run comparison | `rejects_forged_pass` |
| replay-2 | return `Ok` once the charter matches, skipping round replay | `rejects_fabricated_quote`, `rejects_extra_round`, `rejects_forged_pass` |
| package-1 | make the reading-presence check always pass | `inconsistent_coverage_is_refused_even_with_recomputed_digests`, `failed_install_preserves_current` |
| package-2 | ignore the deferred set in the presence check | all three deferred-using tests |
| jsonl-1 | drop line numbers from record errors | both jsonl tests (`jsonl.rs:115`, `:160`) |
| jsonl-2 | skip nested fields instead of refusing them | `jsonl_refuses_duplicates_nested_bad_records_and_heading_split` |

## Findings

### B1 (blocking): JSONL silently changes record values (findings 1 and 2)

**1. Duplicate keys in a record are resolved last-wins.** `jsonl_sources`
parses each line into `serde_json::Value`, and its map keeps the last
duplicate. A record that names two IDs is published under the second. The
same happens to `content`, `url` and metadata keys. The row says to refuse
bad records, and AGENTS rule 4 forbids silent substitution.

**2. Numbers are re-rendered from `f64`.** Metadata numbers pass through
`Number::to_string()`. `1e2` becomes `"100.0"`, `-0` becomes `"-0.0"` and
`18446744073709551616` becomes `"1.8446744073709552e+19"`. Distinct large
integers collapse to one string, so an exact `select` on the source digits
misses. The row says to retain scalar fields without guessing. The pinned
congress records are all strings (`tutorial/congress/prep/src/main.rs:247-286`,
`:362-390`), so this does not affect `case.congress`. It does affect any other
prepared file.

**3 (non-blocking, same file).** `id`, `content` and `url` consisting only of
whitespace are accepted, because `validate` checks only `is_empty`.

Reproducer: place this file at `rewrite/crates/ceek/tests/zz_audit_probe.rs`,
then run `cargo test --locked --test zz_audit_probe -- --nocapture` from
`rewrite/`. At `872c9ca` it printed `dup id key: Ok(["b"])`,
`dup meta key: Ok({"kind": "two"})`,
`numbers: Ok({"n1": "1.0", "n2": "100.0", "n3": "1.8446744073709552e+19", "n4": "-0.0"})`
and `whitespace: Ok(1)`.

```rust
use ceek_corpus::Recipe;
fn sources(body: &str) -> anyhow::Result<Vec<corpus_protocol::Document>> {
    let recipe: Recipe = serde_json::from_value(serde_json::json!({
        "corpus": "probe", "scope": "probe", "custody": "Personal",
        "split_headings": false,
        "ontology": { "fields": { "record.note": "Many" } }
    })).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("p.jsonl");
    std::fs::write(&path, body).unwrap();
    recipe.sources(&path)
}
#[test]
fn probe() {
    let ids = |r: anyhow::Result<Vec<corpus_protocol::Document>>| {
        r.map(|d| d.iter().map(|d| d.id.clone()).collect::<Vec<_>>())
    };
    println!("dup id key: {:?}", ids(sources(r#"{"id":"a","content":"x","url":"u","id":"b"}"#)));
    println!("dup meta key: {:?}", sources(r#"{"id":"a","content":"x","url":"u","kind":"one","kind":"two"}"#).map(|d| d[0].metadata.clone()));
    println!("numbers: {:?}", sources(r#"{"id":"a","content":"x","url":"u","n1":1.0,"n2":1e2,"n3":18446744073709551616,"n4":-0}"#).map(|d| d[0].metadata.clone()));
    println!("whitespace: {:?}", sources(r#"{"id":" ","content":" ","url":" "}"#).map(|d| d.len()));
}
```

**Smallest correction.** The repair stays within the jsonl row's two files
and needs no dependency or manifest change.

- `ceek-corpus/src/recipe.rs`: parse each line with a private
  `Deserialize` type whose `visit_map` collects `(String, Value)` pairs and
  returns `de::Error::custom("duplicate key {k}")` on a repeated key. That
  is about 20 lines on the existing `serde`. Render a number only when
  `n.is_i64() || n.is_u64()`. Refuse any other number with
  `"number field {key} is not an exact integer; quote it as a string"`.
  Refuse `id`, `content` or `url` when `trim().is_empty()`.
- `ceek/tests/jsonl.rs`: add these failing cases to the refusal table:
  `{"id":"a",...,"id":"b"}` → `duplicate key id`,
  `{...,"kind":"one","kind":"two"}` → `duplicate key kind`,
  `{...,"n":1e2}` and `{...,"n":18446744073709551616}` → `not an exact integer`,
  `{"id":" ",...}` → `empty id`. Add one positive assertion that
  `18446744073709551615` and `-5` are kept exactly. While there, reopen both
  records after reinstall, not only `a`. The row says "their original
  bytes" (finding 5).

An alternative to refusing non-integer numbers is serde_json's `raw_value`
feature, which keeps the source text. That is a manifest change and needs a
director or operator decision. This audit recommends refusal: it is
fail-closed, and the error tells the preparer how to fix the file.

### Non-blocking

4. **`build --metadata` overwrites JSONL metadata.** At
   `ceek/src/main.rs:100-106`, the host replaces a document's whole metadata
   map with the `--metadata` entry. With a JSONL source, the record's own
   fields disappear without notice. Owner: `wire`. It should refuse
   `--metadata` with a `.jsonl` source, or refuse key collisions.
5. **The jsonl test reopens one of its two records after reinstall**
   (`jsonl.rs:93-95`). The fix is folded into B1.
6. **The jsonl line-number check is loose.** It accepts `line 1` or
   `line 2` and skips two cases (`jsonl.rs:157-160`). Every error does carry
   the line, and mutant jsonl-1 was still caught. Noted only.
7. **`select` judges a key unknown against the slice it is given**
   (`select.rs:43-47`). This follows the row. `wire` and `groups` should pass
   the full pinned document set, so that a key absent only from a filtered
   subset is not refused as unknown.
8. **`Run::verify` relies on deterministic `ResearchPort::support`.** It
   replays `advance`, which calls `support`. With `ceek_evidence::support`
   that is deterministic. A model-backed port would fail replay rather than
   pass silently. This is fail-closed and needs no change. `report` should
   keep it in mind.
9. **`rewrite/README.md` still describes only Markdown directory sources.**
   The API doc on `Recipe::sources` covers the library. Owner: `wire`, which
   owns the README and exposes JSONL build.

## Contract checks that passed

- **jsonl:** maps `id`/`content`/`url` to id/text/origin and copies custody
  from the recipe. It keeps string, number and bool fields, refuses `null`,
  arrays and objects with line numbers, sorts by ID, refuses duplicate IDs,
  and refuses `split_headings` before reading. A malformed replacement leaves
  `CURRENT` unchanged. The failure comes from `sources`, before the store is
  touched.
- **select:** checks the exact metadata conjunction and the case-sensitive
  literal. `total` is counted before `limit`, and IDs are ordered. It refuses
  duplicate IDs, unknown keys, empty literals and a zero limit. It is pure
  `alloc`.
- **replay:** checks the pin, then the plan, then the charter. It rebuilds
  each saved round with `begin`/`advance` and compares the whole run,
  including claims, gaps and `finished`. A paused run must be a prefix of the
  replay. It takes `&self`, and tests show runs are unchanged after
  rejection. Saved claims are only ever compared, never used as evidence.
- **package:** `verify_package` is `layers::load(package, expected, None)`.
  It shares the loader, derives the index in memory and takes no root or
  lock. Reading presence is checked against the recipe and deferred set on
  every load, so install and open check it too. The test snapshots the whole
  temp tree, contents and mtimes, around each verification.
