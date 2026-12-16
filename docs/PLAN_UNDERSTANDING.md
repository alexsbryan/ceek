# The Understanding plan — the U execution detail

> The program plan is `docs/TWO_SYSTEMS_PLAN.md`; the charter is
> `docs/TWO_SYSTEMS.md` §4; the inventory is
> `docs/CORPUS_ENGINE_MAP.md` and `docs/ENRICHMENT_CORE.md`; the gates
> are `docs/GATES.md`; the dependency discipline is `docs/LAYOUT.md`.
> This is the U system's execution detail.

## 0. The shape

The U core is the **language and the ports**:

- corpus, recipe, ontology, typed records, reader, pass contract, typed
  query, snapshot/prebuilt, provenance/custody, refusals;
- the ports: `IndexStore`, `RecordStore`, `Source`/`Acquirer`/`Extractor`,
  `EnrichmentPass`, `Reader`, `Inference`, `ObjectStore`, `SnapshotStore`.

The periphery is everything else: the Index/Search Store, the Record/Read
Store, the source/content packs, the pass packs, the authoring, the
analysis/governance/brief apps, the code/update/sharding/sync/PII/asset,
the inference and HF stores. The core links none of them.

The **done** is `core-v1` at P7: the language holds its invariants, the
plugin test holds, and the core's roadmap ends.

## 1. The inventory (P0/P1)

The exact code split is `docs/ENRICHMENT_CORE.md` §4 and
`docs/CORPUS_ENGINE_MAP.md` §2. The baseline is ontology-v1 at
`4b029d3d0`; the new layers are the typed records, the reader, the pass
and the typed query.

The U core is ~30–40k product; the current code without the stores is
~35–40k. The budget is 30k. The gap is the P1 economizing pass:

- the recipe's extractor/acquirer family configs become pack configs;
- the simple chunkers/filters only; the semantic/threaded/portal chunkers
  and the ranking filters are periphery;
- the reader/resolve keeps the typed records and the RESOLVE, not the
  old atlas analysis/investigation/code;
- the in-memory doubles are test code, not product;
- the `IndexStore`/`RecordStore` contracts/types stay; the store
  implementations are periphery.

If the language lands above 30k, the operator's raise is asked only
after the pass; the commit names the reason, what the pass cut, and why
the rest could not be found.

## 2. P1 — the language

### The crates and modules

`understanding-core`:

```text
corpus/       Corpus, CorpusId, CorpusMeta, CorpusRef, embed space
recipe/       parse, validate, install, the core schema, the prebuilt
ontology/     OntologyV1, atoms/edges, validation, version
records/      Record, RecordId, resolve/derived/read fields, refs
reader/       DocumentRead, windows, typed statements
pass/         EnrichmentPass, registry, checkpoint, namespace
query/        Query, Answer, ModelStamp, the typed read
snapshot/     the manifest, the sha/embed check, the prebuilt
ports/        IndexStore, RecordStore, Source/Acquirer/Extractor,
              Inference, ObjectStore, SnapshotStore
errors/       the named refusals
```

The in-memory `IndexStore`/`RecordStore`/`SnapshotStore` live under the
test configuration; they are not product. The fixture corpus is 10
documents with a 3-term ontology. The first pass is `DocumentPass`
(title/summary), the thinnest pass that proves the reader/pass port.

### The order

1. **Types and refusals** — the §2.1 closed set; the named errors.
2. **Recipe** — parse/validate/install; the hash; the `[prebuilt]`.
3. **Ontology** — the closed kinds; the version; the unknown-field
   refusal.
4. **Records** — the typed value, per-document, derived, provenance,
   custody, chunk refs; the RESOLVE.
5. **Reader** — the window and the typed statements; the provenance.
6. **Pass** — the port, the registry, the checkpoint, the namespace.
7. **Query** — the typed read; the answer's model stamp.
8. **Snapshot** — the manifest, the sha and embed check, the install.
9. **The fixture** — build, search, pass, query, snapshot, refuse.
10. **The gates** — the U rows in `GATES.md`; the plugin test; the
    no-link; the size.

### The exit

The fixture demo in `docs/TWO_SYSTEMS_PLAN.md` §3 (the U half); the U
gates the fixture holds; the core surface unchanged; ≤30k; no periphery
link. The real stores/source/pass/service are P4.

## 3. P4 — the adapters and the service

The first periphery crates:

- **`understanding-index`** — the `Index/Search Store` (`corpus-index`):
  the chunk row, the index metadata, the hybrid search, the evidence;
  the `IndexStore` port; the plugin test.
- **`understanding-read`** — the `Record/Read Store` (`atlas-reader`):
  the records/read/governance/inventory; the `RecordStore`/`Read` ports;
  the plugin test.
- **`understanding-source`** — the source/content packs: bulk/HF/HTTP/
  local, HTML/PDF/office/OCR, Wikipedia/Gutenberg/OpenAlex/chat; shared
  with DR's fetch; the `Source`/`Acquirer`/`Extractor` ports.
- **`understanding-pass-document`** (or the first real pass) — the first
  pass that writes typed records from the real reader; the plugin test.
- **`understanding-serve`** — the protocol server; composes the core, the
  stores, the source and the pass; the `corpus-serve` binary.
- **`understanding-cli`** — the admin: build, enrich, snapshot, install,
  doctor, card.
- **The prebuilt** — the HF/local install; the embed/sha check; the
  clean-store demo.

The exit: a real recipe builds a corpus; the real stores search/read; the
pass writes typed records; the prebuilt installs on a clean store; the
service answers the protocol; the U core stays ≤30k; each adapter/pass
changed no core code.

## 4. The gates

The U rows are `docs/GATES.md`. The P1 fixture holds U-1..U-9, U-11,
U-12; U-4 with the in-memory snapshot; U-10 (publish classes) is
completed at P4, and U-4 is re-run with the real prebuilt at P4. The
plugin test, the no-link and the size run at P1, P4 and P7.

## 5. The risks

| Risk | Trigger | Mitigation |
|---|---|---|
| The language lands at 35–40k | the P1 size gate | the economizing pass; cut the old recipe configs, the semantic chunkers, the old analysis; the operator's raise if the invariants need it |
| The pass/reader port is wrong | the P1 `DocumentPass` and the P4 real pass | the thinnest pass first; change the port before P4; a core version if structural |
| The stores/pass are slower or larger | P4 | the plugin test; the store/pass budgets; the perf demo; the slice ships without the full pass |
| The source/content sharing is underspecified | P4/P5 | the U's Content Extraction is the first service; the DR's fetch uses it or stays separate; the shared `Source`/`Custody`; P6 |
| The core absorbs a periphery | any milestone | the plugin test, the no-link, the §2.1 surface; the freeze checklist |

## 6. The done

P7, with the DR core: the U `core-v1`; the freeze checklist; the core
roadmap ends. P8 is the periphery's roadmap; P9 is svrngs. A core change
after P7 is an invariant fix or a compatibility-versioned amendment, not
a feature.
