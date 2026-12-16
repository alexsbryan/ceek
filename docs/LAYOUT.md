# The layout — three repositories, one shared crate

> The boundary is `docs/TWO_SYSTEMS.md`; the plan is
> `docs/TWO_SYSTEMS_PLAN.md`; the wire is `docs/PROTOCOL.md`. This is
> the dependency discipline the plan's no-link gate checks.

## The repositories

```text
deep-research/                 the DR system
  crates/
    dr-wire/                   the research wire types (request/frame/progress/report)
    dr-core/                   the loop, the gate, the report, the run dir
    dr-serve/                  the host, the routes, the jobs, the page
    dr-cli/                    the `dr` client
  demo/two-systems/            the P3 skeleton + the P6 golden scripts
  scripts/check.sh             fmt, clippy, tests, the gates, the size, the no-link

understanding/                 the U system
  crates/
    understanding-core/        the language: types, recipe, ontology, records,
                               reader, pass, query, snapshot, ports, errors
    understanding-serve/       the protocol server; composes the core + the periphery
    understanding-cli/         the admin: build, enrich, snapshot, install
    understanding-index/       the Index/Search Store (the `corpus-index` port)
    understanding-read/        the Record/Read Store (the `atlas-reader` port)
    understanding-source/      the source/content packs (shared with DR)
    understanding-pass-*/      the pass packs (the first: DocumentPass)
    understanding-author/      the authoring/bench/catalog (periphery)
  demo/golden/                 the P4/P6 real-corpus demo
  scripts/check.sh             the same gates, the U sizes, the no-link

corpus-protocol/               the only shared code
  src/                         the wire types, the client, the version
  tests/                       the conformance
```

The **core** of each system is the first crate. The rest are periphery:
they may depend on the core and the protocol; the core may depend on
neither.

## The dependency rules

| Crate | May depend on | Must not depend on |
|---|---|---|
| `dr-wire` | the shared IDs | `dr-core`, `dr-serve`, `corpus-protocol` (the research wire is DR's, not the corpus protocol) |
| `dr-core` | `dr-wire`, `corpus-protocol` (types/client) | `understanding*`, `svrngs`, `commonwealth-ai`, a corpus builder/index/reader |
| `dr-serve` | `dr-core`, `dr-wire`, `corpus-protocol`, the host | U's crates |
| `dr-cli` | `dr-wire`, `corpus-protocol`, the client | `dr-core` (the client does not carry the loop) |
| `understanding-core` | `corpus-protocol` (types) | the stores, source/content, passes, authoring, analysis, serve, DR, svrngs |
| `understanding-serve` | `understanding-core`, the stores, source, passes, `corpus-protocol` | the DR |
| `understanding-index` | `understanding-core` (the `IndexStore` port), `corpus-protocol` | the passes, source, authoring, DR |
| `understanding-read` | `understanding-core` (the `RecordStore`/`Read` ports) | the passes, source, authoring, DR |
| `understanding-source` | `understanding-core` (`Source`/`Acquirer`/`Extractor` ports), `corpus-protocol` | the stores, passes, DR's run code |
| `understanding-pass-*` | `understanding-core` (`EnrichmentPass`/`Reader` ports) | the stores, source, authoring, DR |
| `corpus-protocol` | serde + the shared IDs | every U/DR/svrngs crate |

The DR's `ResearchPort` is an internal port; its live corpus adapter uses
the protocol client. The DR never imports a U crate; U never imports a DR
crate. The only shared code is `corpus-protocol`.

## The version

- `corpus-protocol` carries `PROTOCOL_VERSION`; the `Capabilities`
  response names it; the client refuses an unsupported version.
- P0 freezes **0.1.0**; P7 freezes **1.0.0**. The development
  dependency is a path; the release pins a tag/rev.
- The U service and the DR client declare the protocol version they
  speak; the `CorpusRef`/report name the corpus's identity; the report
  names the protocol version it used.
- A breaking wire change is a new major version, a new tag, and both
  systems' conformance updated. It is not a core change to either
  system's language.

## The no-link gate

`scripts/check.sh` in each repository fails when:

- `understanding-core` reaches a store, source, pass, authoring,
  analysis, serve, DR or svrngs crate;
- `dr-core` reaches a U crate, a corpus builder/index/reader, svrngs or
  commonwealth-ai;
- the DR links anything shared with U except `corpus-protocol`;
- the U links anything shared with DR except `corpus-protocol`;
- a shared database, run dir or index root appears across the two.

The check is the dependency graph (`cargo tree`/the manifest) plus an
import scan. The plant: add a forbidden dependency; the gate must fail
before it passes.

## The demo

- `deep-research/demo/two-systems/` — the P3 skeleton and the P6 golden
  scripts; they build the U binary from the sibling checkout, start the
  two services, run the question, and check the report, the citations,
  the verdicts and the refusals. The demo is a script + the expected
  artifacts, not shared code.
- `understanding/demo/golden/` — the real corpus recipe, the fixture
  sources, the expected records, the prebuilt.
- `corpus-protocol/tests/` — the client/server conformance and the
  version mismatch.
- The run is recorded; the plan's `demo/` artifacts are the evidence.

## The check script

Each repository's `scripts/check.sh` exits 0 only when:

1. the principle/invariant tests pass;
2. the fmt and clippy pass;
3. the size gate passes (U 30k, DR 21k, protocol 2k);
4. the no-link gate passes;
5. the plugin test passes (the surface diff is empty for a new
   pass/source/store/domain/model/app/corpus);
6. the demos that the checkout can run pass; a demo that cannot run is
   **never-ran**, not skipped.

The two scripts share no code; the protocol's conformance is run from
both. The operator's size raise and the trust floor are the only
overrides, and both are signed in the commit.
