# Two-corpus ontology query

The operator approved the promise 13 query-frame Addition on 2026-12-02. The CLI opens two installed corpus versions with the existing `ontology query` verb:

```sh
ceek-enrich ontology query --corpora sec-id,court-id --file question.json --json
```

`question.json` has two existing typed queries, one for each corpus:

```json
{
  "local": {"target_type":"company","filters":[],"relations":[],"aggregate":"none"},
  "peer": {"target_type":"case","filters":[],"relations":[],"aggregate":"none"}
}
```

The operator approved a second Addition for the source-pinned party bridge on 2026-12-02. The court recipe may declare `[enrichment.ontology.party_bridges]` with a relative JSONL `path` and its lowercase `sha256`. Registration copies that exact table and each referenced raw source into the installed recipe. Each `party_bridge_v1` row has a numeric normalized SEC CIK, a pinned SCDB case ID/docket/U.S. citation, a filer-party hop, ordered numeric procedural hops, separate Supreme Court party-role pins, and both source snapshots. Raw file and byte-span hashes are recorded in the row and reopened at query time. The independent auditor checks whether the pinned source actually asserts the procedural and party claims; a hash alone does not establish meaning.

The court graph derives a `company` record, the selected case's `docket` and `cite`, and a `party_in_case` claim with `__derived_by_party_bridge` receipt only from a verified installed row. A cross-domain link requires that claim and matching `identifier_proof` on reciprocal `cross_corpus_edges.json` records, selected SEC and court atoms, the original current document pins when named, and exact source snapshots. Identifier checks use complete tokens: `123` cannot match `1234`, and `01-2` cannot match `01-20`; a CIK may have the SEC's ten-digit zero padding. Rebuilding with an empty bridge table removes prior outside-identifier proof edges from both graphs while preserving unrelated name edges. The query reports both recipe/atlas/edge hashes and the full source path, labels the result `derived`, and makes zero model calls. A name-detector edge or a manually labelled `outside_identifier` trace without the matching proof cannot link. Missing and ambiguous steps are explicit gaps; malformed rows, stale pins and snapshot mismatches return `query_invalid`. `--snapshot` is not accepted in two-corpus mode.

Install stamps the index it actually wrote: the local partition until finalization, or the canonical index on a legacy in-place ingest. A completed canonical index outranks a newer partition when reading. A completed full resolve separately stamps the atlas with the registered recipe hash only if the recipe was unchanged throughout resolve, the selected index stamp agrees, and the initialized ontology has not drifted. Every resolve attempt clears an older atlas stamp first. The two-corpus query compares both stamps against the current registered recipe bytes for each corpus and returns `query_invalid` if either is absent or differs. Editing an installed recipe under the same corpus ID, then rerunning install without resolve, cannot rename an older atlas version. Both corpora must be rebuilt and fully resolved with these stamps before a two-corpus query can be admitted.

The present SEC and court stores predate this Addition and have no installed party bridge rows or reciprocal proof edges. On those stores the query reports a gap and cannot pass promise 13. The 2026-12-02 independent source audit found only one of ten prospective pairs with an externally checkable numeric procedural chain; nine remain unproven, and no row under this schema has yet been acquired and installed. A fresh independent draw is required after source acquisition and graph build. This change does not draw a key or move the scoreboard.

The query reads bridge records; it does not infer or create them. Before a scored run, an independent auditor verifies the recorded identifiers and party status against the pinned outside sources and seals the table and both graph versions. The exact operator act is recorded in `/tmp/p13-additional-frame-act-k4a6q8jb/operator-review.md` (SHA-256 `d2789715f425a970fd3ee8ccdc8a4b96a6fd0769de84b7c3cb22e7c1386aa9c2`).
