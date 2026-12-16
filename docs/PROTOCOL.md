# The corpus protocol — the only shared code

> The boundary is `docs/TWO_SYSTEMS.md` §5; the layout is
> `docs/LAYOUT.md`. This is the wire v0. It is frozen at P0 (0.1.0) and
> at P7 (1.0.0). The admin side — build, enrich, snapshot, install — is
> U's CLI/service, not this protocol; the DR's run never builds a corpus.

## 1. Shape

- **Transport:** loopback HTTP/JSON. One service (U's `corpus-serve`), one
  client (the DR's corpus adapter). No mesh, registry or remote default.
- **Version:** `PROTOCOL_VERSION`; the `Capabilities` response names it;
  a client refuses an unsupported version. A breaking change is a new
  major, a new tag, and both systems' conformance updated.
- **Auth:** none in the standalone loopback. In the svrngs tenant the
  `x-svrngs-key` is the host's; the wire is unchanged; the service
  enforces the owner's corpora.
- **Read-only for the DR:** the protocol exposes reads and capabilities;
  it never exposes build/enrich/snapshot/install. The `Capabilities`
  says `read_only: true`. The DR's `ResearchPort` is internal; its live
  corpus adapter is this client.
- **The shared crate:** `corpus-protocol` holds the types, the client and
  the version. It depends on serde and the shared IDs; it does not depend
  on U, DR or svrngs.

## 2. The methods

| Method | Request | Response |
|---|---|---|
| `GET /v1/capabilities` | — | `Capabilities` |
| `POST /v1/corpora/open` | `CorpusRef` | `CorpusMeta` |
| `POST /v1/corpora/search` | `{ CorpusRef, SearchRequest }` | `Vec<SearchHit>` |
| `POST /v1/corpora/chunks` | `{ CorpusRef, Vec<ChunkId> }` | `Vec<Chunk>` |
| `POST /v1/corpora/records` | `{ CorpusRef, Vec<RecordId> }` | `Vec<Record>` |
| `POST /v1/corpora/query` | `{ CorpusRef, Query }` | `Answer` |
| `GET /v1/corpora/status` | `CorpusRef` (query) | `Progress` |

`open` validates the corpus is present and its recipe/embed/ontology/
prebuilt match the `CorpusRef`; a mismatch is a named error. `search`
uses the corpus's stamped embed space; a request cannot select another.
`chunks` and `records` are batched reads; a missing id is named, never
dropped. `query` is the typed read; the analysis/brief kinds are apps,
not this protocol. `status` is the corpus's build/enrich progress.

The admin (`understanding-cli corpus build|enrich|snapshot|install`) is
the provider's; it is not a route in this protocol and the DR never
calls it. The provider's service may expose the admin under `/admin`
with the host's authority; that is not the shared contract.

## 3. The types

The published language (the names are the contract):

- **Identity/facts:** `CorpusId`, `ChunkId`, `RecordId`, `CorpusRef`
  (`corpus_id`, `recipe_hash`, `embed_space`, `ontology_version`,
  `prebuilt_sha?`), `RecipeRef` (`id`, `hash`, `schema_version`),
  `EmbedSpace` (`model`, `dimension`, `alias?`), `OntologyRef`
  (`version`, `hash?`), `PrebuiltRef` (`repo`, `filename`, `sha256`),
  `Source` (`id`, `kind`, `uri?`, `license?`, `retrieved_at?`),
  `Custody` (`public-web | peer | personal`), `Provenance` (`source`,
  `custody`, `derived`, `model?`, `quote?`).
- **Reads:** `SearchHit` (`chunk_id`, `score`, `snippet?`), `Chunk`
  (`chunk_id`, `corpus_id`, `doc_id`, `text`, `content_hash`, `source`,
  `custody`, `provenance`, `ordinal`), `Record` (`record_id`,
  `corpus_id`, `kind`, `fields`, `per_document`, `derived`, `provenance`,
  `custody`, `chunk_refs`, `ontology_version`), `Query` (the typed read),
  `Answer` (`records`, `chunks`, `model_stamp`, `provenance`), `ModelStamp`
  (`model`, `alias?`, `version?`), `SearchRequest` (`text`, `limit`,
  `filters?`).
- **Jobs:** `Capabilities` (`protocol_version`, `corpora`, `embed_spaces`,
  `ontology_versions`, `passes`, `limits`, `read_only`), `Progress`
  (`state`, `processed`, `total`, `message?`).
- **The DR side:** `ReportRef`, `ResearchPackageRef` are DR's; the
  package names the `CorpusRef` and the protocol version. They are not
  routes in this protocol.

`Query`/`Answer` carry no report verdict; `Record` carries no report
claim. `Chunk`/`Record` carry their provenance and custody; an absent
field is an error, never a default.

## 4. The refusals

| Error | When |
|---|---|
| `UnsupportedProtocol` | the client's/ service's version is not supported |
| `CorpusNotFound` | the `CorpusRef` is unknown to the service |
| `CorpusVersionMismatch` | the recipe/ontology/prebuilt does not match the ref |
| `EmbedSpaceMismatch` | the search/query/answer would cross embed spaces |
| `OntologyVersionMismatch` | the record/ontology version is unsupported |
| `ChunkNotFound` / `RecordNotFound` | a requested id is absent |
| `QueryInvalid` | the typed query is not valid for the corpus |
| `CapabilityUnavailable` | a requested read is not exposed |
| `Internal` | a named service failure; never a silent empty |

Every error is a typed body with a code and a message; the client maps it
to its own error. An empty result is a valid empty list with the named
filters, not a `CorpusNotFound`.

## 5. The handshake

1. The DR's client calls `capabilities`; checks the protocol version and
   the corpus's `CorpusRef` in the list.
2. `open` returns the `CorpusMeta`; the client compares the recipe hash,
   embed space, ontology version and prebuilt sha to its `CorpusRef`.
3. A mismatch refuses before any search; the report's `CorpusRef` names
   what it opened.
4. The DR's run reads search/chunks/records/query; the corpus's version
   is stamped in the report manifest; a follow-up names the same
   `CorpusRef` and the parent.

The `CorpusMeta` is `CorpusRef` + `chunk_count`, `record_count`,
`created`, `passes`; it is the one place the counts live.

## 6. The conformance

`corpus-protocol/tests/` runs a fixture server and the client:

- the capabilities/open/search/chunks/records/query/status round trip;
- a version mismatch refuses;
- an embed/ontology/prebuilt mismatch refuses;
- a missing chunk/record is named;
- an empty search is an empty list, not an error;
- the client never sends a build/enrich/snapshot/install call.

The plant for each: a version bump; a mismatched ref; a missing id; a
silent empty. The conformance is run from both repositories; the
cross-system demo is P3/P6.

## 7. Versioning

- **0.1.0** at P0: the read surface above, no admin.
- **1.0.0** at P7: the same surface, frozen; the conformance; the tags.
- The development dependency is a path; the release pins a tag/rev. A
  change to a type/route is a wire version, not a change to either
  system's core language. A core change is separate (`core-v1`).
- The `Capabilities`/report name the version; a mismatch is refused, not
  downgraded. There is no silent fallback.
