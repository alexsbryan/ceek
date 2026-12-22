# Audit: clients and maps (REVIEW-audit-clients)

Audited at lane commit `2255133f03faadb90c25a34384686aed7aa8d9b1` on
2026-12-22. The audit covers the four contracts before this row in
`ralph/next/ceek-breadth/STATE.md`: endpoints, http, sessions and pages.
It checks them against `case.clients` in `quality/rewrite/acceptance.toml`
and the clients line of `quality/rewrite/DONE.md`. Paths are relative to
`rewrite/crates/` unless they start at the repository root.

**Closed at `45fb345cf5f8b6a4b0ddc2d88fd0161bb9d2107f` (director repair
of B2a). No blocker remains. B1, B2 and B2a are closed. B3 is routed to
`app` and stays open until `app` lands, but it no longer blocks this
audit. Findings 4–13 do not block, and each is routed to a named row. See
"Re-verification at `45fb345`" below.**

The earlier re-verification at `8d872f16fb70312a3e3f6b54117edeff68274de5`
(director repair of B1 and B2, B3 routed to `app`) did not close the
audit. It found B2a, a variant of B2 that the repair left open: a writer
allowed only `allowed/` built `allowed/new/../link/../escaped-root` and
created `outside/escaped-root`.

The original verdict at `2255133` follows unchanged.

**Verdict: failed. Three findings block, B1–B3, and go to the director
before `app` wires the clients.** The four adapters agree where they
overlap. One `ask` request gives byte-equal JSON through the CLI, MCP, chat
and HTTP. So do the capability manifests. One read-only install refusal
gives the same `(capability_denied, read-only, install)` triple through MCP,
chat and HTTP, the CLI prints the same message, and no root is created. A
partial selector is refused before I/O everywhere. All four row tests pass,
and five planted mutants were each caught by a row test. The blockers:

- **B1.** An explore revision delta is computed over the limited page only.
  It reports a document and a group that are still held as `removed`.
- **B2.** Path authorization resolves `..` before symlinks. A path through a
  symlink inside an allowed root reaches a corpus outside it. This breaks
  case.clients' "deny unauthorized paths".
- **B3.** The live pages cannot be wired as the row plan is written. The
  viewer needs `describe` and `openDocument`, and no host operation supplies
  either. A browser read port needs a UI file, and `app` owns none.

Findings 4–13 do not block. Each names the row that should take it.

## Ledger

| Row | Unit commits | Paths (all owned by the row) | Source / test lines (claimed = measured) | Mutants caught by the row test |
| --- | --- | --- | --- | --- |
| endpoints | `6e5e354` | `ceek/src/api.rs`, `ceek/src/api/consult.rs`, `ceek/tests/endpoints.rs` | +2255−3 / +1326 | delta-changed |
| http | `034e426`, `9c99a9e` | `ceek/src/http.rs`, `ceek/src/main.rs`, `ceek/tests/http.rs` | +1377−25 / +780−1 | ro-install, http-origin |
| sessions | `10dbfcc`, `81918f8` | `ceek/src/lib.rs`, `ceek/src/sessions.rs`, `ceek/tests/sessions.rs` | +1635−1 / +915−1 | ro-install, session-inventory |
| pages | `dab3a10` | `rewrite/ui/{index.html,app.js,style.css,test.mjs}`, `ceek/tests/pages.rs` | +1302 / +995 | delta-changed, ui-utf16 |

The line counts come from `git log --no-walk --numstat -M <commits>`, and
each matches the delta in its commit body. Every commit body names a failing
command, a passing command and its skipped proof. No row file changed after
its last unit commit. `git diff --stat <last unit> HEAD -- <row paths>`
printed nothing for all four. The one exception is `main.rs` (+29), which
comes from `034e426`. No manifest or lockfile moved:
`git diff --stat c4d8711 HEAD -- rewrite/Cargo.lock rewrite/Cargo.toml rewrite/crates/ceek/Cargo.toml`
printed nothing.

## Commands run

| Command (from) | Result |
| --- | --- |
| `cargo test --manifest-path rewrite/Cargo.toml --locked --offline -p ceek --test endpoints --test http --test sessions --test pages` (root) | **passed**: endpoints 5, http 7, pages 4, sessions 9 |
| `node --test rewrite/ui/test.mjs` (root) | **never ran directly**: this session's permissions refused `node`. The same suite runs inside `pages.rs::ui_node_suite_passes_with_builtins_only` (`node --test test.mjs` in `rewrite/ui`), which passed above and failed on the ui-utf16 mutant with two `✖` node cases. |
| `python3 -I scripts/setup_copy.py <lane root> /tmp/clients-audit/fresh` | copied `rewrite/` with its target into a disposable tree |
| `cargo test --manifest-path /tmp/clients-audit/fresh/rewrite/Cargo.toml --locked --offline -p ceek --test zz_clients -- --nocapture --test-threads=1` | **passed 7/7**. Output quoted under each finding. Reproducer SHA-256 `cfd51879…76512`. |
| five mutants with `mutate.py` (SHA-256 `744f8d58…7e224a`), each followed by the row tests plus `zz_clients` with `--no-fail-fast` | each mutant failed at least one row test (table below) |
| `diff -r --exclude=target --exclude=zz_clients.rs <lane>/rewrite /tmp/clients-audit/fresh/rewrite` after the restores | no output |
| `cargo xtask rewrite` (root), twice | **passed** both times: exit 0, final line `passed`, 48 `test result: ok` lines, 0 `FAILED` |

## The integrated reproducer: one request and one refusal through four adapters

The reproducer is `crates/ceek/tests/zz_clients.rs`, copied into the
disposable tree only. Its source is at the end of this file. It builds a
synthetic JSONL corpus. It sends each call through the CLI as a child
process with `env_clear()`, through `Session::handle_mcp` (MCP), through
`Session::chat_call` (chat), and through `http::handle` in process (HTTP).
No live model and no socket are involved.

- **Same request.** `ask record.cost` gave equal JSON values from CLI
  stdout, MCP `structuredContent`, the chat tool result and the HTTP body:
  `ASK equal across 4 adapters: 2 rows`. Chat `content` text parses to the
  same value as its `structured` field. `capabilities` was also equal
  across all four: `CAPABILITIES equal across 4 adapters: 44 operations`.
- **Same refusal.** A read-only install of a valid package:

  ```text
  REFUSAL cli stderr: Error: read-only capability cannot perform install
  REFUSAL mcp: {"code":"capability_denied","detail":{"capability":"read-only","operation":"install"},"message":"read-only capability cannot perform install"}
  REFUSAL http 403: {"capability":"read-only","kind":"capability_denied","message":"read-only capability cannot perform install","operation":"install"}
  ```

  The normalized `(kind|code, capability, operation)` triple is equal for
  MCP, chat and HTTP. The CLI prints only the text (finding 8). The target
  root did not exist afterwards.
- **Partial selector.** A citation without `quote_hash` returned
  `missing_selector` with field `quote_hash` from MCP, chat and HTTP
  (status 400). The CLI reads its citation from a file and refuses through
  serde instead: `Error: invalid partial.json: missing field quote_hash`.
  That is a refusal before any reopen, but in different words (finding 8).
- **Operation matrix** at this revision. `Capability::Writer.operations()`
  lists 44 operations:

  ```text
  MCP/chat tools: 44 missing []
  HTTP routes: 26 missing ["build", "check", "compare", "inspect-archive", "join", "keep-query", "pack", "publish", "rebuild", "refresh", "render-verified", "research", "resume", "reuse", "rulings", "update-journal", "verify-package", "verify-run"]
  CLI commands: 33 missing ["challenge", "citation-chain", "claims", "consult", "explore", "investigate", "map", "questions", "render-investigation", "resume-investigation", "survey"]
  ```

  case.clients lists capability negotiation, recipe test, install, progress,
  search, exact reads, align, verify, consult, prove, falsify and the
  correction journal. HTTP covers all of these. MCP and chat cover all of
  them. The CLI covers all of them except consult. The live views (`map`,
  `explore`, `claims`) are reachable only through MCP, chat and HTTP
  (findings 4 and 5).

## Projection fields against the viewer's expectations

`rewrite/ui/app.js:3-12` declares the read port the viewer expects.
`api/consult.rs:1355-1840` and `corpus-protocol/src/lib.rs:89` define what
the host returns.

| Viewer expects | Host supplies | Effect when wired |
| --- | --- | --- |
| `map({at, since, group_by, time_by})` → `at, since, documents[{id, document, origin, custody, record_hash, time, group}], groups[{id, value, documents}], missing, delta` | `MapProjection`, the same field names | matches |
| `explore({at, since, fields, contains, by, limit})` → `total, matched, missing, fields, groups, documents, delta` | `ExploreProjection`, the same field names, but no `total_groups` | groups cut off by the page are not flagged; the delta is page-relative (B1) |
| `claims({at, since})` → `claims[{id, fact, citation, quote, origin, custody, text_hash}], delta` | `ClaimProjection`, the same | matches. Host IDs are `claim:doc:start:end:field:subject:value`; the synthetic port uses a shorter form, which is harmless |
| `reopen(citation)` → `quote`, optional `text` for in-context highlight | `Read` → `Passage{quote, origin, text_hash, custody, facts, single_valued}`, no `text` | the viewer falls back to marking the whole quote (`app.js:160-163`); the scalar range check at `app.js:303-311` never runs on live data |
| `describe()` → `corpus, scope, revision, current, dates, missing_media, revisions` | no operation. `Progress` gives `at` and coverage only; scope lives in the recipe | scope, missing media and prior revisions show "not reported". Stale-view detection needs `describe.current` (`app.js:117-124`), so it never fires live (B3) |
| `openDocument(document)` → `text` or `quote` with optional `start/end` | no operation. `Read` needs a full exact citation, and map documents carry none | map and explore document buttons cannot open a receipt live (B3) |
| an HTTP transport for the port | `POST /v1/corpus/{map,explore,claims,read}` exist; `index.html:19-25` takes `globalThis.ceekRead` or `?synthetic=1` | no JS adapter turns the routes into a read port. Assets must be registered at `/map`, `/explore`, `/claims`, `/app.js` and `/style.css` (B3) |

Navigation: `routeOf` (`app.js:18-24`) accepts any path ending in `/map` or
`/explore`, and any path containing `/claims/`. The HTTP adapter serves only
exact asset paths (`http.rs:179`). The integration owner must register one
asset per view path. Refresh moves the pin to the current revision and sets
`since` to the old pin. `viewAt` pins an older revision. Both match the
host's `at`/`since` semantics, which `pages.rs:255-311` checks.

## Negative controls

Each mutant came from `mutate.py` in the disposable copy. It was applied,
then the four row tests and `zz_clients` ran with `--no-fail-fast`, then the
mutant was restored.

| Mutant | Change | Caught by |
| --- | --- | --- |
| ro-install | read-only `Capability::allows` permits `Install` (`api.rs:88`) | http `read_only_install_is_refused_before_io` (`http.rs:263`) and `cancellation_refuses_work_and_read_only_routes_are_explicit` (`:637`); sessions `read_only_role_denies_mutations…` (`:451`), `tool_inventory…` (`:208`), `stdio_framing…` (`:913`); zz `b_…` (`:193`). endpoints passed 5/5: its authority test does not try an install. |
| http-origin | the Origin check is skipped (`http.rs:392`) | http `bad_path_wrong_origin_and_asset_allowlist` (`http.rs:322`) only |
| session-inventory | `Session::tools` ignores the capability (`sessions.rs:250`) | sessions `tool_inventory_is_explicit_about_role_capability…` (`sessions.rs:196`) only |
| delta-changed | `diff_fingerprints` never reports `changed` (`consult.rs:1381`) | endpoints `projections_have_stable_ids_and_revision_deltas` (`endpoints.rs:1156`); pages `projections_cover_93_matches…` (`pages.rs:307`) and `claims_expose_unicode_scalar_offsets…` (`pages.rs:427`) |
| ui-utf16 | `highlightScalars` slices UTF-16 units (`app.js:43-45`) | pages `ui_node_suite_passes_with_builtins_only` (`pages.rs:442`): node `✖ Unicode scalar highlighting uses code points rather than UTF-16 units` and `✖ map edges open a document receipt and highlight its exact span` |

## Findings

### B1 (blocking, routed to the director; `ceek/src/api/consult.rs` has no later owner): an explore delta over a limited page reports held IDs as removed

`explore_projection` (`consult.rs:1682-1721`) builds both fingerprints from
`explore_parts(…, limit)` (`consult.rs:1587-1662`). The parts hold only the
first `limit` selected documents and the first `limit` groups, so
`diff_fingerprints` compares two pages. Reproducer `d_…`: 12 documents,
explore with `limit 10`, then one new document that sorts first.

```text
EXPLORE matched 13 shown 10 groups 10
EXPLORE delta added ["document:doc-00", "group:bucket:bucket-doc-00"] removed ["document:doc-10", "group:bucket:bucket-doc-10"] changed 11
```

`doc-10` is still in the pinned map. The viewer prints this delta as
`Removed: document:doc-10, group:bucket:bucket-doc-10` (`app.js:140`). A
document that only scrolled off a page is presented as removed. That
contradicts the charter ("a miss in a limited view cannot prove absence")
and the documented limited-view rule for `select` and `groups`. The
projection also drops `Groups::total_groups`, so neither the delta nor the
viewer can tell that groups were cut off.

**Smallest correction** (`consult.rs` only):

1. Compute the explore delta over every matched document and every group,
   with no limit. Alternatively, return no delta when `matched > limit` and
   say why.
2. Add `total_groups` to `ExploreProjection`.
3. Add a row test with this reproducer: a new first document, `limit 10`,
   and `removed` must stay empty.

### B2 (blocking, routed to the director; `ceek/src/api.rs` is next owned by `app`): `..` after a symlink escapes an allowed root

`normalized` (`api.rs:1871-1910`) pops `..` lexically and only then
canonicalizes. The operating system resolves the symlink first. Reproducer
`e_…`: the allowed root is `allowed/`, and `allowed/link` points to
`outside/deep`. The direct path `outside/secret-root` is refused with
`PathDenied`. `allowed/link/../secret-root` becomes `allowed/secret-root`
lexically and is authorized. The store then opens
`outside/deep/../secret-root`, which is `outside/secret-root`:

```text
ESCAPE /tmp/.tmp3YSuyu/allowed/link/../secret-root -> Ok("ok")
ESCAPE http 200
```

A read-only host returned the outside corpus's pin, through `dispatch` and
through `GET /v1/corpus/progress`. Every adapter shares this check, and the
same path also reaches writers. case.clients rejects unauthorized paths. A
client cannot create the symlink itself, but symlinks inside a user's
folders are common.

**Smallest correction:** canonicalize the longest existing prefix before
applying any `..`. Simplest is to refuse `Component::ParentDir` outright
after the first existing ancestor. Add a row test with this symlink. The
CLI allows every path it names (`main.rs:529-532`), so the CLI is unaffected.

### B3 (blocking, routed to the director; owners of `rewrite/ui/*` and the host API): the live views have no host source for `describe` and `openDocument`, and `app` owns no UI file

`app` must "wire … live pages … including exact highlighted receipts". It
owns `main.rs`, `http.rs`, `sessions.rs` and `api.rs`. The viewer, however,
loads its port from `globalThis.ceekRead` (`index.html:22`). A browser port
over the HTTP routes is JavaScript, in `index.html`, `app.js` or a new
asset. No future row owns those files. On the host side:

- `describe()` has no operation. Without `current`, a stale view is never
  flagged (`app.js:117-124`). Scope, missing media and prior revisions
  render as "not reported", so the pages contract's "display scope, dates,
  missing media and prior revisions" fails on live data.
- `openDocument()` has no operation. `Read` needs a full exact citation
  (`api.rs:302-330`), and `MapDocument` and `ExploreDocument` carry none. A
  map edge therefore cannot open a receipt live.
- `Passage` has no text (`corpus-protocol/src/lib.rs:89-100`), so a live
  claim highlights only its quote, never the quote in context.

**Smallest correction** (director's choice):

1. Give `app` ownership of `rewrite/ui/index.html` (or a new
   `rewrite/ui/port.js`) for an HTTP read port.
2. Add a read-only host operation that reports a root's corpus, scope,
   current pin and held revisions, for `describe`.
3. Choose one of two ways to open a document:
   - an exact document read by `(at, document, record_hash)`, refusing a
     mismatched hash; or
   - map and explore items that carry a first exact citation per document.

   Either keeps "no digest-only fallback".

The live `missing_media` source can be named absent until media exists.

### 4 (non-blocking, route to `app`): the capability manifest disagrees with the HTTP routes

`GET /v1/capabilities` returns the host's 44 operations (`http.rs:472`).
Eighteen of them have no HTTP route and return 404 (matrix above).
Negotiation over HTTP therefore advertises calls the transport refuses. The
CLI advertises the same 44 operations but has only 33 commands. Report the
operations each adapter actually serves, or route all of them.

### 5 (non-blocking, route to `app`, as already planned): the release binary does not reach eleven operations or MCP

`main.rs:301-518` maps no CLI command to consult, questions, survey,
investigate, resume-investigation, citation-chain, challenge,
render-investigation, map, explore or claims. `sessions::serve_mcp_stdio`
(`sessions.rs:569`) is exported, but no command calls it. `app`'s scope
covers both. `app.rs` should include the case.clients CLI consult.

### 6 (non-blocking, route to `app`): HTTP drops typed refusal detail that MCP and chat keep

`host_error_response` (`http.rs:276-307`) maps `HostError::Operation` to
`kind: "operation"` and drops the `Refusal` subtype. It also drops the
`PathDenied` path and the `StalePin` expected and current pins. Reproducer
`f_…`:

```text
SUBTYPE mcp {"code":"operation_failed","detail":{"kind":"unknown_field"},"message":"unknown field: no.such"}
SUBTYPE http 422 {"kind":"operation","message":"unknown field: no.such"}
```

The http contract says to "preserve typed errors". Carry the same detail as
`sessions::structured_from_host` (`sessions.rs:619-679`).

### 7 (non-blocking, boundary, route to `app`): MCP cancellation cannot stop a running call

`serve_mcp` handles one line at a time (`sessions.rs:464-483`). `tools/call`
dispatches without a `Cancellation` (`sessions.rs:436`). A
`notifications/cancelled` is therefore read only after the call it names
has finished. It then lingers and refuses a later request that reuses the
id. Reproducer `g_…`: the first call returned `isError: false`, and the
repeat got `-32800 request cancelled`. The module doc admits "cooperative
and synchronous". A long `investigate` over MCP still cannot be stopped.
The HTTP server's cancellation is server-wide, not per request, and its
accept loop serves one connection at a time with a 30-second read timeout
(`http.rs:1013-1031`). That matters for `app`'s "loss of service" check.

### 8 (non-blocking, route to `clients`): the CLI's refusals are text and its selector refusal uses other words

The CLI prints `Error: <message>` to stderr with exit 1. That is the same
message as the others, with no kind or code. A partial citation file fails
in serde (`missing field quote_hash`), not as `missing exact selector`. The
differential suite must normalize CLI refusals from message text and map
the serde refusal explicitly, without counting it as a disagreement.

### 9 (non-blocking, route to `app`): `survey` and `investigate` require `pins` in MCP and chat but not in HTTP

The tool table marks `pins` as required (`sessions.rs:1244-1248`).
`SurveyBody` and `InvestigationBody` default it to `[]` (`http.rs:790`,
`:799`). The host accepts `[]` as all unpinned (`consult.rs:104`). One
request shape is accepted by HTTP and refused by MCP.

### 10 (non-blocking, route to `app`): `serve` defaults to a writer and allows the working directory

`main.rs:285-294` serves as `Writer` unless `--read-only` is given, and
allows the current directory as a root. That is a loopback-only writer by
default. `app` must "validate local-only defaults". Decide and document
which default is meant.

### 11 (nit, route to `endpoints`' next owner): claim IDs join unescaped parts with `:`

`consult.rs:1753-1761` builds `claim:{document}:{start}:{end}:{field}:{subject}:{value}`.
A subject or value containing `:`, such as a time like `10:30`, can make two
facts in one span share an ID. The fingerprint map then keeps only one of
them. This audit did not construct such a collision. It is reasoned from
the code only.

### 12 (nit, route to `pages`' next owner): a test comment contradicts its assertion

`pages.rs:399` says "a later edit produces a new claim ID". Line 426 asserts
that the ID is unchanged and listed as `changed`. The assertion is the
intended behaviour, and the commit body says so.

### 13 (non-blocking, route to `endpoints`' next owner): the endpoints authority test never tries a read-only install

The ro-install mutant passed `endpoints` 5/5. It was caught by the http and
sessions row tests. `authority_checks_are_identical_for_all_endpoints`
checks the new operations only.

## Re-verification at `8d872f1`

The director's repair is commit `8d872f16fb70312a3e3f6b54117edeff68274de5`
("Director: repair clients audit B1 and B2, route B3 to app"). It changes
`ceek/src/api.rs` `normalized` (+21−24), `ceek/src/api/consult.rs` (+16−5)
and `ceek/tests/endpoints.rs` (+134−1, two new tests). It also amends the
`app` line of `ralph/next/ceek-breadth/STATE.md`. The re-verification ran on
2026-12-22.

| Command (from) | Result |
| --- | --- |
| `git rev-parse HEAD`; `git status --short` (lane) | `8d872f16…`; clean |
| `python3 -I /tmp/clients-audit/scripts/setup_copy.py <lane root> /tmp/clients-reverify/fresh`, then the reproducer copied in | fresh disposable copy. The reproducer's SHA-256 is still `cfd51879…76512`. `diff -r --exclude=target --exclude='zz_clients*' <lane>/rewrite /tmp/clients-reverify/fresh/rewrite` printed nothing |
| `cargo test --manifest-path /tmp/clients-reverify/fresh/rewrite/Cargo.toml --locked --offline -p ceek --test zz_clients --test zz_clients_reverify --no-fail-fast -- --nocapture --test-threads=1` | zz_clients **5 passed, 2 failed**: the two that failed are `d_` and `e_`, the B1 and B2 probes, which assert the defect is present. zz_clients_reverify **1 passed, 1 failed** (`h_`, B2a). Output below |
| `cargo test --locked --offline -p ceek --test endpoints --test http --test sessions --test pages` (`rewrite/`) | **passed**: endpoints 7 (was 5; +2 repair tests), http 7, pages 4, sessions 9 |
| `node --test rewrite/ui/test.mjs` (root) | **never ran directly**: the session's permissions refused `node` again. The suite runs inside `pages.rs`, which passed |
| `cargo xtask rewrite` (root) | **passed**: final line `passed`, 48 `test result: ok` lines, 0 `FAILED` |
| the B2a correction below applied in the copy only, then `--test zz_clients_reverify --test endpoints --test http --test sessions --test pages --test dispatch --test actions` | **all passed**: reverify 2, endpoints 7, http 7, sessions 9, pages 4, dispatch 5, actions 9. The copy's `api.rs` was then restored from the lane, and the run above was repeated on it |

### B1: closed

```text
EXPLORE matched 13 shown 10 groups 10
EXPLORE delta added ["document:doc-00", "group:bucket:bucket-doc-00"] removed [] changed 14
```

`removed` is empty, and `doc-10` is no longer reported. `d_` fails at its
assertion that `removed` contains `document:doc-10`. That assertion checked
for the defect, so the failure is the expected result. The 14 changed IDs are
real. The reproducer's `records()` sets each cost from the record's
position, so inserting `doc-00` changes every older record's content. It
also changes the `author` and `bucket` field counts. `total_groups` is added
(`consult.rs:1573-1575`), and the new row test
`explore_delta_over_a_limited_page_keeps_held_documents` checks 12, then 13.
The delta is now computed over every match (`consult.rs:1703-1716`, limit
`usize::MAX`).

### B2: closed for the audited path

```text
ESCAPE /tmp/.tmplz5gqx/allowed/link/../secret-root -> Err("path /tmp/.tmplz5gqx/allowed/link/../secret-root is outside allowed roots")
```

`e_` panics with `escape refused: Err(PathDenied …)`, which is the expected
result. The new row test `parent_after_a_symlink_cannot_leave_an_allowed_root`
covers four escapes and three positive controls.

### B2a (new, blocking, routed to the director; `ceek/src/api.rs` is next owned by `app`; closed at `45fb345`): a missing component, then `..`, then a symlink, lets a writer create outside the allowed root

The repaired `normalized` (`api.rs:1875-1903`) stops canonicalizing at the
first missing component. It then resolves the rest lexically, and a `..`
still pops. `authorize` (`api.rs:1074-1085`) checks the normalized path, but
`execute` receives the original path. `Store::build` runs
`fs::create_dir_all` on that path (`ceek-corpus/src/store.rs:51`). That
creates the missing component, so the later `..` and the symlink then
resolve for real. Probe `h_`: `allowed/link -> outside/deep`, `allowed/new`
does not exist, and the writer allows only `allowed/`:

```text
RESIDUAL writer build /tmp/.tmpyyiWue/allowed/new/../link/../escaped-root -> Ok(CorpusRef)
RESIDUAL outside/escaped-root exists=true allowed/escaped-root exists=false allowed/new exists=true
```

The control works: the direct path `outside/escaped-root` is `PathDenied`.
A reader with the same shape is not affected. The kernel cannot walk the
missing `new/..`, so probe `i_` gets
`Ok(Progress at=None state=Absent)`, an absence rather than the outside pin.
Once the writer has created `allowed/new`, the repaired check resolves the
same path to `outside/…` and denies it. The gap is writer-only: any writer
operation that creates its target under the requested path. `build` was run.
`pack`, `install` and the report directories go through the same authorize,
then create, step. That part is reasoned from the code, not run. The old
lexical check had the same gap, so B2a predates the repair. The repair
narrowed B2 but did not close it.

**Smallest correction** (`api.rs` `normalized`, one match arm, checked in
the disposable copy only):

```rust
            Component::ParentDir if !exists => {
                return Err(HostError::PathDenied {
                    path: path.to_path_buf(),
                });
            }
```

With the arm in place, `h_` gives `Err(PathDenied …)` and nothing is
created. `i_` gives `PathDenied`. Every existing row test still passes (table
above). The failing caller for the row test is `h_` below: a writer `Build`
at `allowed/new/../link/../escaped-root` must be `PathDenied`, and
`outside/escaped-root` must not exist. It fits beside
`parent_after_a_symlink_cannot_leave_an_allowed_root` in
`ceek/tests/endpoints.rs`.

### B3: routed

`ralph/next/ceek-breadth/STATE.md`'s `app` line now owns
`rewrite/ui/index.html` and `rewrite/ui/port.js`. It names a read-only
describe operation (corpus, scope, current pin, held revisions, missing
media named absent). It names an exact document read by `(at, document,
record_hash)` that refuses a mismatched hash with no digest-only fallback,
through every adapter. Its check now covers a stale revision flagged from
describe's current pin and a live map document opening its exact receipt.
That covers all three parts of B3's correction. B3 stays open until `app`
lands. It no longer blocks this audit.

Findings 4–13 are unchanged at `8d872f1`. `c_`, `f_` and `g_` print the
same observations as before.

## Re-verification at `45fb345`

The director's repair is commit `45fb345cf5f8b6a4b0ddc2d88fd0161bb9d2107f`
("Director: repair clients audit B2a"). `git diff --stat 8d872f1 45fb345`
lists `ceek/src/api.rs` (+9−1), `ceek/tests/endpoints.rs` (+59, one new
test) and this file. The `api.rs` change is the one match arm proposed
under B2a, plus a doc comment on `normalized` that says why. The
re-verification ran on 2026-12-22.

| Command (from) | Result |
| --- | --- |
| `git rev-parse HEAD`; `git status --short` (lane) | `45fb345c…`; clean |
| `python3 -I /tmp/clients-audit/scripts/setup_copy.py <lane root> /tmp/clients-reverify-45fb345/fresh`, then both probes copied in from `/tmp/clients-reverify/fresh` | fresh disposable copy. The probe SHA-256s are unchanged: `zz_clients.rs` `cfd51879…76512`, `zz_clients_reverify.rs` `61392aa3…e69b76`. `diff -r --exclude=target --exclude=zz_clients.rs --exclude=zz_clients_reverify.rs <lane>/rewrite /tmp/clients-reverify-45fb345/fresh/rewrite` printed nothing |
| `cargo test --manifest-path /tmp/clients-reverify-45fb345/fresh/rewrite/Cargo.toml --locked --offline -p ceek --test zz_clients_reverify --test zz_clients --no-fail-fast -- --nocapture --test-threads=1` | zz_clients_reverify **2 passed** (`h_`, `i_`). zz_clients **5 passed, 2 failed**: `d_` and `e_`, the B1 and B2 probes, which assert the defect is present, so this failure is expected, as at `8d872f1`. Output below |
| negative control in the copy: `Component::ParentDir if !exists =>` → `Component::ParentDir if !exists && false =>` in `api.rs`, then `--test endpoints --test zz_clients_reverify --no-fail-fast` | endpoints **7 passed, 1 failed**: `parent_after_a_missing_component_cannot_leave_an_allowed_root` panicked at `endpoints.rs:1396:44`. `h_` failed again with `Ok(CorpusRef)`, and `outside/escaped-root exists=true`. `i_` returned `Ok(Progress at=None state=Absent)`. The copy's `api.rs` was then restored from a saved original, and the `diff -r` above again printed nothing |
| `cargo test --manifest-path rewrite/Cargo.toml --locked --offline -p ceek --test endpoints --test http --test sessions --test pages` (root) | **passed**: endpoints 8 (was 7; +1 repair test), http 7, pages 4, sessions 9 |
| `node --test rewrite/ui/test.mjs` (root) | **never ran directly**: the session's permissions asked for approval and the command did not run. The suite runs inside `pages.rs`, which passed |
| `cargo xtask rewrite` (root) | **passed**: exit 0, final line `passed`, 48 `test result: ok` lines, 0 `FAILED` |

### B2a: closed

```text
RESIDUAL writer build /tmp/.tmptrDiw0/allowed/new/../link/../escaped-root -> Err(PathDenied { path: "/tmp/.tmptrDiw0/allowed/new/../link/../escaped-root" })
RESIDUAL outside/escaped-root exists=false allowed/escaped-root exists=false allowed/new exists=false
RESIDUAL reader progress /tmp/.tmpMQOYei/allowed/new/../link/../secret-root -> PathDenied
```

The writer build is refused before anything is created: neither
`outside/escaped-root` nor `allowed/new` exists afterwards. The reader gets
`PathDenied` instead of an absence. The row test
`parent_after_a_missing_component_cannot_leave_an_allowed_root` refuses
three escapes and builds one positive control, `allowed/fresh/root`. The
planted control shows that it catches the B2a path. B2 is still closed:

```text
ESCAPE /tmp/.tmpOzzkvy/allowed/link/../secret-root -> Err("path /tmp/.tmpOzzkvy/allowed/link/../secret-root is outside allowed roots")
```

B1 is still closed (`removed []` with `changed 14`, as at `8d872f1`).

Behaviour change, as the repair commit states: a `..` after a component
that does not exist yet is refused, even when the path would stay inside
an allowed root lexically. By the code (not run), a path such as
`allowed/new/../root` with `new` missing now fails with `PathDenied`, and
the client must name `allowed/root` instead. That is stricter than
necessary, but it is safe.

`pack`, `install` and the report directories share the same `authorize`
step. They were not run with this shape, but they now get the same
`normalized` refusal before any creation. That is reasoned from the code.

## Boundaries and what was not proved

- No socket was used for the four-adapter comparison: HTTP went through
  `http::handle`. The wire framing rests on `http.rs`'s own ephemeral
  loopback test, which passed.
- No browser ran. The viewer was exercised only through its node suite with
  synthetic ports, inside `pages.rs`. `node --test` itself never ran in this
  session (see Commands run).
- No live `/map`, `/explore` or `/claims` page exists yet (B3), so
  case.clients' "exercise live pages" stays open.
- Recipe test, search, align, verify, prove, falsify and the correction
  journal were not compared across adapters here. Only their reachability
  (the matrix) was checked. The `clients` row owns the full differential
  suite.
- The synthetic corpora here establish nothing about tutorial or benchmark
  parity.

## Scope and delta

This row adds only `rewrite/audits/clients.md`. No source or test line in
the tree changed. The reproducer and the mutants lived in
`/tmp/clients-audit/fresh` and are reproduced below. The re-verification
used `/tmp/clients-reverify/fresh`. Its probe is also reproduced below, and
it too changed no tracked source or test line. The second re-verification,
at `45fb345`, used `/tmp/clients-reverify-45fb345/fresh` with the same
two probes, unchanged. It changed no tracked source or test line.

## The reproducer: `crates/ceek/tests/zz_clients.rs` (copy only)

```rust
//! REVIEW-audit-clients reproducer. Disposable copy only; never committed.
//! One identical request and one identical refusal through CLI, MCP, chat
//! and HTTP, the operation matrix, and probes for the audit's findings.
#[path = "../src/http.rs"]
mod http;

use ceek::api::{Capability, Host, PROTOCOL_VERSION, Reply, Request};
use ceek::sessions::{ChatToolCall, Session};
use corpus_protocol::CorpusRef;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn recipe(cwd: &Path) -> PathBuf {
    let path = cwd.join("recipe.json");
    write_json(
        &path,
        &json!({
            "corpus": "clients-audit",
            "scope": "Synthetic client audit corpus",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [
                { "field": "record.cost", "pattern": "cost (?<value>£[0-9]+)", "subject": "record" }
            ]
        }),
    );
    path
}

fn records(path: &Path, ids: &[String]) {
    let lines: Vec<String> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            json!({
                "id": id,
                "content": format!("synthetic candidate record {id} cost £{}", 100 + i),
                "url": format!("https://example.test/{id}"),
                "author": "Ada",
                "bucket": format!("bucket-{id}"),
            })
            .to_string()
        })
        .collect();
    fs::write(path, lines.join("\n") + "\n").unwrap();
}

fn build(host: &Host, root: &Path, recipe: &Path, source: &Path) -> CorpusRef {
    match host
        .dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root: root.into(),
                recipe: recipe.into(),
                source: source.into(),
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
        .unwrap()
    {
        Reply::CorpusRef(at) => at,
        other => panic!("expected pin, got {other:?}"),
    }
}

fn cli(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ceek"))
        .current_dir(cwd)
        .env_clear()
        .args(args)
        .output()
        .unwrap()
}

fn cli_json(cwd: &Path, args: &[&str]) -> Value {
    let out = cli(cwd, args);
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn mcp(session: &mut Session, id: u64, name: &str, arguments: Value) -> Value {
    let response = session
        .handle_mcp(json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        }))
        .unwrap();
    assert!(response.get("error").is_none(), "{response:#}");
    response["result"].clone()
}

fn chat(session: &mut Session, id: &str, name: &str, arguments: Value) -> (bool, Value) {
    let result = session.chat_call(&ChatToolCall::new(id, name, arguments));
    let content: Value = serde_json::from_str(&result.content).unwrap();
    assert_eq!(content, result.structured, "chat text and structured differ");
    (result.is_error, result.structured)
}

fn http_call(host: &Host, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let mut headers = BTreeMap::from([("host".to_string(), "127.0.0.1".to_string())]);
    if body.is_some() {
        headers.insert("content-type".into(), "application/json".into());
    }
    let request = http::HttpRequest {
        method: method.into(),
        path: path.into(),
        query: String::new(),
        headers,
        body: body.map(|b| serde_json::to_vec(b).unwrap()).unwrap_or_default(),
    };
    let response = http::handle(
        host,
        &request,
        &http::ServerOptions::default(),
        &http::Cancellation::new(),
    );
    (response.status, serde_json::from_slice(&response.body).unwrap())
}

/// One request (ask) and one capability manifest through all four adapters.
#[test]
fn a_same_request_through_cli_mcp_chat_and_http() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = recipe(cwd);
    let source = cwd.join("records.jsonl");
    records(&source, &["doc-a".into(), "doc-b".into()]);
    let root = cwd.join("store");
    let writer = Host::new(Capability::Writer).allowing(cwd);
    build(&writer, &root, &recipe, &source);

    let args = json!({ "root": root, "field": "record.cost" });
    let via_cli = cli_json(cwd, &["--root", "store", "ask", "record.cost"]);
    let mut session = Session::new(writer.clone());
    let via_mcp = mcp(&mut session, 1, "ask", args.clone());
    assert_eq!(via_mcp["isError"], false);
    let (chat_error, via_chat) = chat(&mut session, "call-1", "ask", args.clone());
    assert!(!chat_error);
    let (status, via_http) = http_call(&writer, "POST", "/v1/corpus/ask", Some(&args));
    assert_eq!(status, 200, "{via_http}");
    assert_eq!(via_cli, via_mcp["structuredContent"]);
    assert_eq!(via_cli, via_chat);
    assert_eq!(via_cli, via_http);
    println!("ASK equal across 4 adapters: {} rows", via_cli["answer"]["rows"].as_array().map_or(0, Vec::len));

    let caps_cli = cli_json(cwd, &["capabilities"]);
    let caps_mcp = mcp(&mut session, 2, "capabilities", json!({}));
    let (_, caps_chat) = chat(&mut session, "call-2", "capabilities", json!({}));
    let (_, caps_http) = http_call(&writer, "GET", "/v1/capabilities", None);
    assert_eq!(caps_cli, caps_mcp["structuredContent"]);
    assert_eq!(caps_cli, caps_chat);
    assert_eq!(caps_cli, caps_http);
    println!("CAPABILITIES equal across 4 adapters: {} operations", caps_cli["operations"].as_array().unwrap().len());
}

/// One refusal (read-only install) through all four adapters, with the
/// normalized (kind, capability, operation) triple and no root created.
#[test]
fn b_same_refusal_through_cli_mcp_chat_and_http() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = recipe(cwd);
    let source = cwd.join("records.jsonl");
    records(&source, &["doc-a".into()]);
    let root = cwd.join("store");
    let writer = Host::new(Capability::Writer).allowing(cwd);
    let at = build(&writer, &root, &recipe, &source);
    let package = cwd.join("package");
    writer
        .dispatch(PROTOCOL_VERSION, Request::Pack { root: root.clone(), directory: package.clone() })
        .unwrap();
    let reference = cwd.join("reference.json");
    write_json(&reference, &serde_json::to_value(&at).unwrap());
    let clean = cwd.join("clean");
    let args = json!({ "root": clean, "directory": package, "reference": reference });
    let reader = Host::new(Capability::ReadOnly).allowing(cwd);

    let out = cli(cwd, &["--read-only", "--root", "clean", "install", "package", "reference.json"]);
    assert!(!out.status.success());
    let cli_text = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let mut session = Session::new(reader.clone());
    let via_mcp = mcp(&mut session, 1, "install", args.clone());
    let (_, via_chat) = chat(&mut session, "call-1", "install", args.clone());
    let (status, via_http) = http_call(&reader, "POST", "/v1/corpus/install", Some(&args));
    assert!(!clean.exists(), "a refused install created the root");

    let mcp_error = &via_mcp["structuredContent"]["error"];
    let triple = |kind: &Value, capability: &Value, operation: &Value| {
        (kind.as_str().unwrap().to_string(), capability.clone(), operation.clone())
    };
    let n_mcp = triple(&mcp_error["code"], &mcp_error["detail"]["capability"], &mcp_error["detail"]["operation"]);
    let n_chat = triple(&via_chat["error"]["code"], &via_chat["error"]["detail"]["capability"], &via_chat["error"]["detail"]["operation"]);
    let n_http = triple(&via_http["error"]["kind"], &via_http["error"]["capability"], &via_http["error"]["operation"]);
    assert_eq!(status, 403);
    assert_eq!(n_mcp, n_chat);
    assert_eq!(n_mcp, n_http);
    assert_eq!(n_mcp.0, "capability_denied");
    assert_eq!(n_mcp.1, "read-only");
    assert_eq!(n_mcp.2, "install");
    // The CLI has only the message text; the same text appears in the others.
    assert!(cli_text.contains("read-only capability cannot perform install"), "{cli_text}");
    assert_eq!(mcp_error["message"], "read-only capability cannot perform install");
    assert_eq!(via_http["error"]["message"], "read-only capability cannot perform install");
    println!("REFUSAL cli stderr: {cli_text}");
    println!("REFUSAL mcp: {mcp_error}");
    println!("REFUSAL http {status}: {}", via_http["error"]);

    // Partial selector: the three structured adapters name the field; the
    // CLI file path refuses through serde with a different vocabulary.
    let partial = json!({ "at": at, "document": "doc-a", "record_hash": "x", "start": 0, "end": 1 });
    let read_args = json!({ "root": root, "citation": partial });
    let via_mcp = mcp(&mut session, 2, "read", read_args.clone());
    let (_, via_chat) = chat(&mut session, "call-2", "read", read_args.clone());
    let (status, via_http) = http_call(&reader, "POST", "/v1/corpus/read", Some(&read_args));
    assert_eq!(via_mcp["structuredContent"]["error"]["detail"]["field"], "quote_hash");
    assert_eq!(via_chat["error"]["detail"]["field"], "quote_hash");
    assert_eq!((status, via_http["error"]["selector"].clone()), (400, json!("quote_hash")));
    write_json(&cwd.join("partial.json"), &partial);
    let out = cli(cwd, &["--read-only", "--root", "store", "read", "partial.json"]);
    assert!(!out.status.success());
    println!("PARTIAL cli stderr: {}", String::from_utf8_lossy(&out.stderr).trim());
}

/// Which host operations each adapter can reach.
#[test]
fn c_operation_matrix() {
    let host = Host::new(Capability::Writer);
    let ops: BTreeSet<String> = Capability::Writer
        .operations()
        .into_iter()
        .map(|op| serde_json::to_value(op).unwrap().as_str().unwrap().to_string())
        .collect();
    let tools: BTreeSet<String> = Session::new(host).tools().into_iter().map(|t| t.name).collect();
    let routes: BTreeSet<String> = http::API_ROUTES
        .iter()
        .map(|(_, path)| match *path {
            "/v1/recipe/test" => "recipe-test".to_string(),
            other => other.rsplit('/').next().unwrap().to_string(),
        })
        .collect();
    let help = cli(Path::new("/"), &["--help"]);
    let help = String::from_utf8_lossy(&help.stdout).to_string();
    let mut cli_ops: BTreeSet<String> = help
        .lines()
        .skip_while(|line| !line.starts_with("Commands:"))
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .map(|name| match name {
            "keep" => "keep-query".to_string(),
            "archive" => "inspect-archive".to_string(),
            other => other.to_string(),
        })
        .filter(|name| name != "help" && name != "serve")
        .collect();
    cli_ops.insert("refresh".into()); // build --refresh
    let missing = |set: &BTreeSet<String>| ops.difference(set).cloned().collect::<Vec<_>>();
    println!("HOST operations: {}", ops.len());
    println!("MCP/chat tools: {} missing {:?}", tools.len(), missing(&tools));
    println!("HTTP routes: {} missing {:?}", routes.len(), missing(&routes));
    println!("CLI commands: {} missing {:?}", cli_ops.len(), missing(&cli_ops));
    assert!(missing(&tools).is_empty());
    assert!(tools.is_subset(&ops) && routes.is_subset(&ops) && cli_ops.is_subset(&ops));
    // Pinned observation at the audited revision.
    assert_eq!(routes.len(), 26);
    for op in ["consult", "map", "explore", "claims", "survey", "investigate", "challenge"] {
        assert!(!cli_ops.contains(op), "CLI now exposes {op}; update the audit");
    }
}

/// Finding: an explore delta over a limited page reports a document and a
/// group that are still held as "removed".
#[test]
fn d_explore_delta_reports_paged_out_ids_as_removed() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = recipe(cwd);
    let source = cwd.join("records.jsonl");
    let ids: Vec<String> = (1..=12).map(|i| format!("doc-{i:02}")).collect();
    records(&source, &ids);
    let root = cwd.join("store");
    let writer = Host::new(Capability::Writer).allowing(cwd);
    let pin1 = build(&writer, &root, &recipe, &source);
    let mut more = vec!["doc-00".to_string()];
    more.extend(ids.iter().cloned());
    records(&source, &more);
    let pin2 = build(&writer, &root, &recipe, &source);
    let Reply::Explore(explore) = writer
        .dispatch(
            PROTOCOL_VERSION,
            Request::Explore {
                root: root.clone(),
                at: Some(pin2.clone()),
                since: Some(pin1.clone()),
                fields: BTreeMap::new(),
                contains: Some("candidate".into()),
                by: Some("bucket".into()),
                limit: 10,
            },
        )
        .unwrap()
    else {
        panic!("expected explore");
    };
    let delta = explore.delta.unwrap();
    println!("EXPLORE matched {} shown {} groups {}", explore.matched, explore.documents.len(), explore.groups.len());
    println!("EXPLORE delta added {:?} removed {:?} changed {:?}", delta.added, delta.removed, delta.changed.len());
    let Reply::Map(map) = writer
        .dispatch(PROTOCOL_VERSION, Request::Map { root: root.clone(), at: Some(pin2), since: None, group_by: None, time_by: None })
        .unwrap()
    else {
        panic!("expected map");
    };
    assert!(map.documents.iter().any(|d| d.document == "doc-10"), "doc-10 is still held");
    assert!(delta.removed.contains(&"document:doc-10".to_string()), "{delta:?}");
    assert!(delta.removed.contains(&"group:bucket:bucket-doc-10".to_string()), "{delta:?}");
    // The projection cannot say how many groups exist beyond the page.
    let value = serde_json::to_value(&explore.groups).unwrap();
    assert_eq!(value.as_array().unwrap().len(), 10);
}

/// Finding: lexical `..` after a symlink inside an allowed root authorizes a
/// path the operating system resolves outside it.
#[cfg(unix)]
#[test]
fn e_symlink_then_parent_escapes_allowed_root() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = recipe(cwd);
    let source = cwd.join("records.jsonl");
    records(&source, &["secret".into()]);
    let outside = cwd.join("outside");
    fs::create_dir_all(outside.join("deep")).unwrap();
    let writer = Host::new(Capability::Writer).allowing(cwd);
    let secret = outside.join("secret-root");
    let pin = build(&writer, &secret, &recipe, &source);
    let allowed = cwd.join("allowed");
    fs::create_dir_all(&allowed).unwrap();
    std::os::unix::fs::symlink(outside.join("deep"), allowed.join("link")).unwrap();

    let reader = Host::new(Capability::ReadOnly).allowing(&allowed);
    // Control: the direct path is denied.
    let denied = reader.dispatch(PROTOCOL_VERSION, Request::Progress { root: secret.clone() });
    assert!(matches!(denied, Err(ceek::api::HostError::PathDenied { .. })), "{denied:?}");
    // Escape: allowed/link/../secret-root is lexically allowed/secret-root.
    let escape = allowed.join("link").join("..").join("secret-root");
    let reply = reader.dispatch(PROTOCOL_VERSION, Request::Progress { root: escape.clone() });
    println!("ESCAPE {} -> {:?}", escape.display(), reply.as_ref().map(|_| "ok").map_err(|e| e.to_string()));
    let Ok(Reply::Progress(progress)) = reply else {
        panic!("escape refused: {reply:?}");
    };
    assert_eq!(progress.at, Some(pin));
    // Same through HTTP.
    let (status, body) = http_call(&reader, "GET", "/v1/corpus/progress", None);
    assert_eq!(status, 400, "{body}"); // missing query; the query form follows
    let mut request = http::HttpRequest {
        method: "GET".into(),
        path: "/v1/corpus/progress".into(),
        query: format!("root={}", escape.display()),
        headers: BTreeMap::from([("host".to_string(), "127.0.0.1".to_string())]),
        body: Vec::new(),
    };
    request.query = request.query.replace('/', "%2F");
    let response = http::handle(&reader, &request, &http::ServerOptions::default(), &http::Cancellation::new());
    println!("ESCAPE http {}", response.status);
    assert_eq!(response.status, 200);
}

/// Finding: HTTP drops the refusal subtype that MCP and chat keep.
#[test]
fn f_http_loses_refusal_subtype() {
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let recipe = recipe(cwd);
    let source = cwd.join("records.jsonl");
    records(&source, &["doc-a".into()]);
    let root = cwd.join("store");
    let writer = Host::new(Capability::Writer).allowing(cwd);
    build(&writer, &root, &recipe, &source);
    let args = json!({ "root": root, "field": "no.such" });
    let mut session = Session::new(writer.clone());
    let via_mcp = mcp(&mut session, 1, "ask", args.clone());
    let (status, via_http) = http_call(&writer, "POST", "/v1/corpus/ask", Some(&args));
    println!("SUBTYPE mcp {}", via_mcp["structuredContent"]["error"]);
    println!("SUBTYPE http {status} {}", via_http["error"]);
    assert_eq!(via_mcp["structuredContent"]["error"]["detail"]["kind"], "unknown_field");
    assert_eq!(via_http["error"]["kind"], "operation");
    assert!(via_http["error"].get("refusal").is_none() && via_http["error"].get("detail").is_none());
}

/// Finding: MCP cancellation only refuses a later request carrying the id.
#[test]
fn g_mcp_cancel_after_call_is_inert_and_lingers() {
    let host = Host::new(Capability::Writer);
    let input = [
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"capabilities","arguments":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}),
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"capabilities","arguments":{}}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let mut output = Vec::new();
    ceek::sessions::serve_mcp_io(host, Cursor::new(input), &mut output).unwrap();
    let lines: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    println!("CANCEL responses: {}", lines.iter().map(Value::to_string).collect::<Vec<_>>().join(" | "));
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["result"]["isError"], false);
    assert_eq!(lines[1]["error"]["code"], -32800);
}
```

## The mutants: `mutate.py`

Run `python3 -I mutate.py <copy-root> apply|restore <name>`. Each mutant
replaces exactly one occurrence, and `apply` refuses otherwise. Each run
kept a `.orig` backup, and `restore` put it back.

| Name | File | Exact replacement |
| --- | --- | --- |
| ro-install | `rewrite/crates/ceek/src/api.rs` | drop the line `                    \| Operation::Install` before `\| Operation::Research` |
| http-origin | `rewrite/crates/ceek/src/http.rs` | `&& !is_loopback_origin(origin)` → `&& false && !is_loopback_origin(origin)` |
| session-inventory | `rewrite/crates/ceek/src/sessions.rs` | `.filter(\|spec\| capability.allows(spec.operation))` → `.filter(\|spec\| { let _ = capability; let _ = spec; true })` |
| delta-changed | `rewrite/crates/ceek/src/api/consult.rs` | `(Some(a), Some(b)) if a != b =>` → `(Some(a), Some(b)) if a != b && false =>` |
| ui-utf16 | `rewrite/ui/app.js` | `chars.slice(0, start).join('')`, `chars.slice(start, end).join('')`, `chars.slice(end).join('')` → `source.slice(0, start)`, `source.slice(start, end)`, `source.slice(end)` |

The copy script is
`shutil.copytree(<root>/rewrite, <dest>/rewrite, symlinks=True)` into a
destination that must not exist yet.

## The re-verification probe: `crates/ceek/tests/zz_clients_reverify.rs` (copy only)

SHA-256 `61392aa314bd273a3c24be218c6687e3f48365a03c0d4e4b0439053ed9e69b76`.

```rust
//! REVIEW-audit-clients re-verification probe at 8d872f1. Disposable copy
//! only; never committed. B2's repair canonicalizes each existing prefix and
//! resolves the rest lexically once a component is missing. These probes ask
//! whether a missing component followed by `..` and then a symlink still
//! authorizes a path the operating system resolves outside the allowed root.
use ceek::api::{Capability, Host, HostError, PROTOCOL_VERSION, Reply, Request};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn inputs(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let recipe = dir.join("recipe.json");
    write_json(
        &recipe,
        &json!({
            "corpus": "reverify",
            "scope": "Synthetic re-verification corpus",
            "custody": "Personal",
            "split_headings": false,
            "ontology": { "fields": { "record.cost": "One" } },
            "rules": [
                { "field": "record.cost", "pattern": "cost (?<value>£[0-9]+)", "subject": "record" }
            ]
        }),
    );
    let source = dir.join("records.jsonl");
    fs::write(
        &source,
        json!({"id":"doc-a","content":"synthetic record cost £10","url":"https://example.test/a"})
            .to_string()
            + "\n",
    )
    .unwrap();
    (recipe, source)
}

/// A writer allowed only `allowed/` builds at
/// `allowed/new/../link/../escaped-root`, where `new` does not exist and
/// `allowed/link -> outside/deep`.
#[cfg(unix)]
#[test]
fn h_missing_component_then_parent_then_symlink_writer_build() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let allowed = base.join("allowed");
    let outside = base.join("outside");
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(outside.join("deep")).unwrap();
    std::os::unix::fs::symlink(outside.join("deep"), allowed.join("link")).unwrap();
    let (recipe, source) = inputs(&allowed);
    let writer = Host::new(Capability::Writer).allowing(&allowed);

    // Control: the direct outside path is denied.
    let direct = writer.dispatch(
        PROTOCOL_VERSION,
        Request::Build {
            root: outside.join("escaped-root"),
            recipe: recipe.clone(),
            source: source.clone(),
            metadata: None,
            refresh: false,
            reader_model: None,
            local_reader_port: None,
        },
    );
    assert!(matches!(direct, Err(HostError::PathDenied { .. })), "{direct:?}");

    let sneaky = allowed.join("new/../link/../escaped-root");
    let reply = writer.dispatch(
        PROTOCOL_VERSION,
        Request::Build {
            root: sneaky.clone(),
            recipe,
            source,
            metadata: None,
            refresh: false,
            reader_model: None,
            local_reader_port: None,
        },
    );
    let outcome = match &reply {
        Ok(Reply::CorpusRef(_)) => "Ok(CorpusRef)".to_string(),
        Ok(other) => format!("Ok({other:?})"),
        Err(e) => format!("Err({e:?})"),
    };
    let escaped = outside.join("escaped-root").exists();
    let inside = allowed.join("escaped-root").exists();
    println!("RESIDUAL writer build {} -> {outcome}", sneaky.display());
    println!("RESIDUAL outside/escaped-root exists={escaped} allowed/escaped-root exists={inside} allowed/new exists={}", allowed.join("new").exists());
    assert!(!escaped, "a writer created a root outside the allowed directory");
}

/// The same shape for a reader: `new` is missing, so the kernel cannot walk
/// `new/..` and the open fails whatever authorization says.
#[cfg(unix)]
#[test]
fn i_missing_component_then_parent_then_symlink_reader() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().canonicalize().unwrap();
    let allowed = base.join("allowed");
    let outside = base.join("outside");
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(outside.join("deep")).unwrap();
    let (recipe, source) = inputs(&base);
    let builder = Host::new(Capability::Writer).allowing(&base);
    let secret = outside.join("secret-root");
    builder
        .dispatch(
            PROTOCOL_VERSION,
            Request::Build {
                root: secret,
                recipe,
                source,
                metadata: None,
                refresh: false,
                reader_model: None,
                local_reader_port: None,
            },
        )
        .unwrap();
    std::os::unix::fs::symlink(outside.join("deep"), allowed.join("link")).unwrap();
    let reader = Host::new(Capability::ReadOnly).allowing(&allowed);
    let sneaky = allowed.join("new/../link/../secret-root");
    let reply = reader.dispatch(PROTOCOL_VERSION, Request::Progress { root: sneaky.clone() });
    println!(
        "RESIDUAL reader progress {} -> {}",
        sneaky.display(),
        match &reply {
            Ok(Reply::Progress(p)) => format!("Ok(Progress at={:?} state={:?})", p.at.as_ref().map(|a| &a.corpus), p.state),
            Ok(_) => "Ok(other)".to_string(),
            Err(HostError::PathDenied { .. }) => "PathDenied".to_string(),
            Err(e) => format!("Err({e})"),
        }
    );
    // Authorization passes (the lexical tail is allowed/secret-root), but the
    // kernel cannot walk a missing `new`, so nothing outside is reached.
    // With the proposed correction the same path is PathDenied instead.
    match reply {
        Ok(Reply::Progress(progress)) => {
            assert!(progress.at.is_none(), "a reader opened a corpus outside the allowed root")
        }
        Err(HostError::PathDenied { .. }) => {}
        other => panic!("{other:?}"),
    }
}
```
