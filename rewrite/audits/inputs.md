# Input inventory for the acceptance cases

Row `REVIEW-inputs`. This audit checks the evidence each case in
`quality/rewrite/acceptance.toml` names against the tracked tree at
`0a9d0d00366c1974bd4158bcb3003375b94ddbeb`. All the git and digest
commands below were run again at `f112afff29552cc80e0c1311be3ba3f5ecf93da6`
and gave the same results. Between the two commits,
`git diff 0a9d0d0 f112aff --stat -- tutorial demo docs crates/corpus-engine-recipes scripts rewrite/fixtures quality/rewrite/acceptance.toml`
is empty. In `rewrite/crates` only the JSONL repair `382312d` changed, and it
adds no input. It is an inventory and gives no
case credit. A missing input stays missing here, and a missing commit is not a
pass. For each case the inputs are sorted into four groups:

- **Runnable input**: material a product build reads.
- **Display data**: rendered output from an earlier run. It may be compared
  against, but never read as input.
- **Holdout or scorer**: answer keys, question sets, truth files and graders.
  They stay out of product inputs.
- **Missing**: material that is absent from the tree, or present only as a URL
  that is not pinned.

No network fetch was made. Nothing was read from the gitignored `upstream/`
directory, from operator staging directories under `$HOME`, from Hugging Face,
GitHub, the IETF or any other remote. No key was read.

## Commands run and what they showed

All commands were run from the repository root.

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. Results: boundaries 2, cli 1, interrupt 1, journeys 9, jsonl 2, package 4, reader 2, replay 6, select 5. `local_model` had 1 test ignored because it needs a named loopback model. Doc-tests: 3 passed in `ceek-research`. |
| `git cat-file --batch-check` on the five object IDs registered for acceptance, history and fixtures | `35b6628…` commit, `df2a550…` commit, `c4529210…` tree, `04e09868…` blob. **`ea3a689…` missing.** `d0a6dfeb` missing, which is expected because it is a llama.cpp commit and not one of ours. |
| `git cat-file --batch-check` on all 30 `ceek = [...]` paths, at `35b6628` and at `HEAD` | All 30 exist. Each has the same object ID at both commits, so none changed after the pin. |
| `git rev-parse HEAD:rewrite/fixtures/falkirk/source` | `c4529210ce9a3d2ac87bb29265addc6bbf822560`, which equals `case.falkirk.source_tree`. |
| `git rev-parse HEAD:rewrite/fixtures/wessex/source/wessex-hoard.md 35b6628…:crates/corpus-engine-recipes/wessex-hoard-doc/wessex-hoard.md` | Both are `04e09868c339389f5251267e4ebdf7b7d9abf6d5`. |
| `sha256sum` on the 8 files of `crates/corpus-engine-recipes/wessex-hoard-read/layers/` | The manifest hash is `410fc387…254d`, which equals the recipe's `manifest_sha256`. All 8 file hashes equal the `sha256` values listed in `cec-manifest.json`. |
| `git rev-parse --verify --quiet ea3a689…^{commit}` | exit 1. The history pin is not in this clone. |
| `git ls-files | grep -iE 'drb|drb2|demo11|demo9|demo8|p5|adversarial|…'` | No output. No DRB or history material is tracked. |
| `git ls-files upstream` | No output. `.gitignore:15` ignores `upstream/`, so it is outside the tracked tree. It was not inspected. |

**Negative control.** I ran `cp rewrite/fixtures/wessex/source/wessex-hoard.md /tmp/…/wessex-neg.md`, then `sed -i 's/Offa/Offo/'` on the copy. `sha256sum` of the copy gave `9dfd410c…361a`. The tracked file gave `eda39029c434b53a143abafdd48f562ac7d90e2ce45b9e1e37f0e3868e427b0c`, and `diff` showed nine changed lines. The digest therefore detects a one-word change. The absent `ea3a689` commit is a second negative result: the check fails closed (exit 1) and does not pass silently.

Two other ways of planting the change were tried. Both `git hash-object` and a scripted loop were refused by this session's permissions, so the control uses `sha256sum` instead. At `f112aff` the same `sed` copy gave the same two digests and nine changed lines. `git hash-object` was refused again.

## Pins that are available in the tree

| Pin | Object | Reproduce with |
| --- | --- | --- |
| ceek control `35b662887184968bb5b758c2eef0f07b1211f9bf` | commit, ancestor of HEAD | `git cat-file -t 35b6628…` |
| registry `df2a5503e7fd3ffd4df576f0d5cc54ce1e18e1ba` | commit | `git cat-file -t df2a550…` |
| Falkirk source tree `c4529210…` | tree, 5 files | `git rev-parse HEAD:rewrite/fixtures/falkirk/source` |
| Wessex source blob `04e09868…` | blob, 10,937 bytes | `git rev-parse HEAD:rewrite/fixtures/wessex/source/wessex-hoard.md` |
| Falkirk file SHA-256 | `act-and-construction.md` `d8d78e95…4945`. This is also the `text_hash` that `proofs/revision.toml` reports. | `sha256sum rewrite/fixtures/falkirk/source/*.md` |
| Model-read Wessex v1 layers | manifest `410fc387…254d` plus 8 file hashes | `sha256sum crates/corpus-engine-recipes/wessex-hoard-read/layers/cec-manifest.json`, then compare each file against its `sha256` in that manifest |
| Congress sources | 15 SHA-256 values with revision-pinned URLs | `tutorial/congress/sources.txt` |
| Congress prepared file | `ab7713fe…1703` | `case.congress.prepared_sha256`, also `FILM=` in `tutorial/congress/prep.sh` |
| llama.cpp commit | `d0a6dfeb28a09831d904fc4d910ddb740da82834`, documents `580b1d3a…3957` | `tutorial/llama/code.sh` (`FILM`, `FILM_DOCUMENTS`) |
| llama.cpp graph | `atoms.json` `7b12715b…1f1b` | `docs/EVIDENCE_LEDGER.md` row 33 |
| SEP published layers | `manifest_sha256` `23f105ac…3733` at `revision = "main"` | `tutorial/sep/sep-all.hub.recipe.toml` |
| Federalist starter | layers `sha256` `dc189da6…031f` | `crates/corpus-engine-recipes/federalist-starter/recipe.toml` |
| Film display data | `congress.json` `c4cbd881…c434`, `map.json` `f94cb853…c4a`, `sep.json` `cd4f181d…39db` | `sha256sum demo/film/data/*.json` |
| DRB-I query file | `149150e4…d1cd9` | Registered only. The file itself is absent, so nothing could be hashed. |

## Per case

### falkirk (spike)

- **Runnable input**: the five raw Markdown files in
  `rewrite/fixtures/falkirk/source`, which are tree `c4529210`, as registered.
  Also the recipe, `first.json` and `second.json`. The four sources and four
  facts in the case are present in that tree.
- **Display data**: none.
- **Holdout or scorer**: the facts in the case itself. The README's expected
  values are documentation, not product input.
- **Missing**: `history = demo/demo11/bars.md` at `commonwealth-ai@ea3a689`.
  The commit is absent.
- **Least input needed**: the single blob `demo/demo11/bars.md`. To check it,
  have the operator import that commit read-only, then run
  `git cat-file -e ea3a689…:research/deep-research/demo/demo11/bars.md`.
  Confirm that `git rev-parse ea3a689…:research/deep-research/demo/demo11/source`
  prints `c4529210…`, which ties the vendored tree to the pin.
- **Access**: this is a private or other repository. Importing it is the
  operator's decision. Its licence (AGPL-3.0-or-later per `rewrite/README.md`)
  has not been rechecked here.

### reuse (spike)

- **Runnable input**: the Falkirk fixtures above.
- **Missing**: `demo/demo11/README.md` and `bars.md` at `ea3a689`, for the
  same reason and with the same preflight. The case's "before any web call"
  needs no web input, because the rewrite has no web path.

### reader (spike)

There are three different Wessex artifacts in the tree. Keep them separate:

1. **Rules fixture (rewrite)**: `rewrite/fixtures/wessex/recipe.json` with the
   source blob `04e09868`. It is read by the pattern reader
   `declared-patterns/1`. `proofs/reader.toml` audited this path. It is not a
   model read.
2. **Model declaration (rewrite)**: `rewrite/fixtures/wessex/model.json`. It
   declares fields only. A model read through it needs a live loopback server,
   `CEEK_READER_MODEL` and local weights. The `local_model` test is ignored in
   `cargo xtask rewrite`. The `rewrite/README.md` measurement names the weights
   by SHA-256 `416428b3…3d50`. Those weights are not in the tree, and no saved
   rewrite-format model-read package is tracked.
3. **Model-read v1 package (old engine)**:
   `crates/corpus-engine-recipes/wessex-hoard-read/`. It was read by
   `qwen/qwen4-35b-a3b` through OpenRouter on 2026-12-20 and embedded with
   Qwen3-Embedding-0.6B. It has 20 documents and 182 atlas rows, and all 8
   layer hashes verified above. Its `ontology/account/read-account.json`
   names `reader_model` `qwen/qwen4-35b-a3b` and gives status `read` for all
   20 documents, so a negative query on it can name 20 documents read. The
   manifest's `embed_space.model_revision` is null. This is the package
   `35b6628:crates/ceek-enrich/tests/read_sample.rs` installs with no model.
   It is identical at the pin and at HEAD (tree `24a33e5e`). The rewrite cannot
   read it: `ceek-corpus/src/layers.rs` reads only its own
   `documents.parquet` layout, and `rewrite/README.md` says "No old formats".

- **Holdout or scorer**: `crates/corpus-engine-recipes/wessex-hoard/truth.json`
  and `wessex-hoard-doc/scorecard.json`, together with
  `crates/ceek-enrich/tests/read_scorecard.rs`. Keep them out of product inputs.
- **Gap**: "install a v1 Wessex package with no models" needs a decision,
  because two inputs could satisfy it:
  - (a) The rewrite imports the existing v1 layers, which are already pinned,
    so nothing needs fetching. This is a compatibility decision for the
    operator.
  - (b) An operator runs the local reader once into a rewrite package and
    checks that package in with its reader stamp and weight digest. This needs
    a live model, which is outside this queue.

  Before either, confirm that the manifest's hash still matches the recipe's
  `manifest_sha256` (the `sha256sum` line above), or for (b) the new package's
  reference. "Relations" has no counterpart in the rewrite protocol, as
  recorded in `proofs/reader.toml`.

### revision (spike)

- **Runnable input**: Falkirk fixtures. The historical scripts
  `demo/revisions.sh`, `demo/citations.sh` and `demo/findings.sh`, plus
  `docs/SERVICE.md`, are tracked and unchanged since `35b6628`.
- **Missing**: nothing. Those scripts drive `ceek-enrich` and `ceek-serve`, so
  they specify the expected behaviour rather than providing input.

### quic (parity)

- **Runnable input**: none tracked. The `tutorial/quic/fetch.sh` and
  `demo/quic/fetch.sh` scripts `rsync` the live IETF archive
  (`rsync.ietf.org::mailman-archive/quic/`, `::proceedings/`). That archive
  has **no revision, date cut or digest pin**. `notes.sh` also calls the
  datatracker API.
- **Display data**: `demo/film/data/map.json` (633,638 bytes, `f94cb853…`).
- **Holdout or scorer**: `demo/quic/desk/keys/*` (24 keys, `q24` is the Seoul
  question), `demo/quic/desk/holdout.txt`, `dev.txt`, `demo/quic/chains/keys/*`
  and `demo/quic/oracle.sh`.
- **Missing**:
  - A frozen mail and minutes snapshot.
  - The 40 session transcripts. These were made with a speech model that ceek
    does not ship (`demo/quic/transcribe.sh`, Parakeet TDT 0.6B v3 and
    Sortformer). Their audio came from ietf.org or YouTube.
- **Least input needed**: an operator-made manifest listing each month's
  `.mail` file and each proceedings file with its SHA-256, as of the film's
  date, kept local.
  - To preflight, run `sha256sum -c` against that manifest before install.
  - Without the transcripts, the case must name them missing rather than
    answer "nobody objected". The case's own rejection already requires that.
- **Licence**: these are IETF open records, and the scripts say "kept local,
  never republished". YouTube audio is subject to YouTube's terms. Using it is
  an operator decision.

### llama (parity)

- **Runnable input**: none tracked. `tutorial/llama/code.sh` fetches the
  `d0a6dfeb…` commit with git and needs no token, then checks the documents
  hash `580b1d3a…`. The 17 query files `tutorial/llama/queries/*.json` are
  tracked, so 17 queries are present. Both recipes are tracked.
- **Display data**: none.
- **Holdout or scorer**: the 60 candidates and 5 audited mismatches. They are
  recorded in `docs/EVIDENCE_LEDGER.md` row 33. The pool file `pool.jsonl`
  `22435b9b…` lives outside the tree.
- **Missing**:
  - The `llama.cpp` checkout. The pin is exact, so fetching it would be
    reproducible.
  - The issues and pull requests record. `tutorial/llama/fetch.sh` needs a
    GitHub token, and the record is unpinned: it moves daily.
  - The row 42 sealed audit: 72,134 documents (`source.jsonl` `1cc4a2c2…`),
    the 1,000 questions (`7b575080…`), the key (`978e19cc…`) and the grader.
    The ledger names them outside the repository, and `docs/TUTORIAL.md`
    says they cannot be redrawn.
- **Least input needed**:
  - (1) The git objects of `ggml-org/llama.cpp@d0a6dfeb`. Preflight with
    `git -C <clone> rev-parse d0a6dfeb…^{tree}`, then
    `code.sh` checks `580b1d3a`.
  - (2) For PR 6127 offline, one saved GraphQL page that contains it, with a
    SHA-256.
  - (3) For the historical 1000/1000, the sealed files with the hashes listed
    in row 42. This needs operator access and is out of scope for this queue.
- **Licence**: llama.cpp is MIT. Per `fetch.sh`, the text of issues and
  comments belongs to its authors under GitHub's terms and must be kept local.

### congress (parity)

- **Runnable input**: none tracked. `tutorial/congress/sources.txt` pins 15
  files by SHA-256 and by revision URL (OptimistFi `f4988e26`, kvenanzi
  `c1f5c723`, congress-legislators `67bc1f25`). `prep.sh` also fetches about
  2,000 govinfo pages that are **not individually pinned**. Only the final
  `congress-119.jsonl` is checked against `ab7713fe…`.
- **Display data**: `demo/film/data/congress.json` (`c4cbd881…`).
- **Holdout or scorer**: the counts in the case (17,967, 4,906, 137, 110 and
  419). The film's audit score is noted as not rebuildable in
  `docs/TUTORIAL.md`.
- **Missing**: the prepared `congress-119.jsonl`.
- **Least input needed**: just that one file. Its pin is already registered.
  Preflight with
  `sha256sum congress-119.jsonl | grep ab7713fedb68b101b23c1e5144a62f13d24c88462de79058b9832480e5221703`
  before any build.
- **Licence**: trades CC-BY-4.0 (attribution needed if shown), speeches and
  legislators CC0, and the govinfo pages are US-government public domain.
  Hugging Face may require `HF_TOKEN` because of HTTP 429 rate limits.

### cityhall (parity)

- **Runnable input**: none. City Hall is a separate project
  (`docs/TUTORIAL.md` chapter 4 links it). Nothing in the tree holds its nine
  feeds or the independent join results for 2026-11-14.
- **Display data**: `demo/film/index.html`.
- **Missing**: the consumer, the nine dated feeds and the independent join
  results. The case already names all three in `requires`.
- **Least input needed**: a dated manifest with one SHA-256 per feed for
  2026-11-14, plus a signed or hashed join result produced outside the
  candidate. Provenance, licence and access are undocumented in this tree.
  These are operator decisions.

### sep (parity)

- **Runnable input**: none tracked. The published build is the **private**
  Hugging Face repo `svrnmesh/sep-all`, 979 MB. Its recipe pins
  `manifest_sha256 23f105ac…` but `revision = "main"`, which is mutable. The
  manifest hash catches drift, but it does not provide an immutable source.
  The rebuild source is the parquet file
  `AiresPucrs/stanford-encyclopedia-philosophy` plus
  `plato.stanford.edu/contents.html`. **Neither has a revision or a digest in
  the tree.**
- **Display data**: `demo/film/data/sep.json` (2,379,741 bytes, `cd4f181d…`).
- **Holdout or scorer**: `tutorial/sep/tour/chinese-room.tsv`, which holds the
  nine answer sentences with their holders.
- **Missing**:
  - The frozen reading.
  - A pinned source.
  - Fresh extraction needs a reader. The film's read cost $40.44 in hosted
    DeepSeek calls (`docs/TUTORIAL.md`).
- **Least input needed**: operator-granted read access to `svrnmesh/sep-all`
  at a commit hash, not `main`. Preflight by comparing that commit's
  `cec-manifest.json` SHA-256 with `23f105ac…` before installing. For fresh
  extraction, a parquet revision and its SHA-256 are also needed.
- **Licence**: the recipe's licence is "Copyright Stanford University
  (educational/research use)". Redistributing a derived package needs a grant.
  Paid reading needs operator approval.

### mail (parity)

- **Runnable input**: none tracked. `demo/mail-game/install.sh` reads the
  Enron maildir (`causholli-m`, `kitchen-l`, `lokay-m`) from an operator
  staging directory. It reads its recipe and models from another local
  checkout. Neither is pinned in the tree.
- **Holdout or scorer**: `demo/mail-game/keys/*` (12 questions for each of
  the three mailboxes, plus `ward`), `kinds.tsv` (12 kinds), `desk/keys/*`,
  `team/oracle.sh` and `tally.sh`. The case requires that the model never sees
  these.
- **Missing**:
  - The three mailboxes.
  - The work-mail recipe.
  - The original tallies by kind and owner. No tracked `runs/<tag>/scores.tsv`
    exists.
- **Least input needed**: a manifest listing each mailbox's files with their
  SHA-256, plus the recipe checked in or pinned by hash, plus the original
  `scores.tsv`. Preflight with `sha256sum -c`.
- **Licence**: the Enron corpus was made public through FERC. No licence file
  is tracked. Republishing it is an operator decision.

### portability (parity)

- **Runnable input**: the docs and checks named in the case are tracked and
  unchanged since the pin. The pinned v1 layer set
  `crates/corpus-engine-recipes/wessex-hoard-read/layers` (verified above) is
  the only real published layer set in the tree, and it includes a licence
  field (AGPL-3.0-or-later).
- **Missing**:
  - A local embedding model for "search by meaning". The layers were embedded
    with Qwen3-Embedding-0.6B, and `model_revision` is null in the manifest.
  - A second layer set from an unrelated same-width embedder for the rejection
    control.
- **Least input needed**:
  - Embedder weights with a SHA-256.
  - A synthetic 1024-dimension layer set made by the test itself. This would
    be a synthetic control, not an external input.

### clients (parity)

- **Runnable input**: docs only (`SERVICE.md`, `CONNECT_A_CHAT_APP.md`,
  `PROTOCOL.md`), plus the scripts in `demo/app/map/`. The live `/map` page
  needs the QUIC record, so it inherits the QUIC gap.
- **Missing**: an installed record. The Falkirk and Wessex fixtures are enough
  for CLI, MCP and HTTP comparisons. A chat client needs a model and is
  outside this queue.

### research (parity)

- **Runnable input**: `scripts/dr-drill.sh` and `scripts/flow.sh` are tracked.
  - `dr-drill.sh` reads `upstream/research/deep-research/demo/p5`, which is
    gitignored, and exits 3 with "could not judge" when it is absent.
  - `flow.sh` installs `federalist-starter` from Project Gutenberg
    `pg1404.txt`. That source is public domain, but it is not digest-pinned:
    only the published layers are pinned, by `dc189da6…`.
- **Missing**:
  - `demo/p5` and `demo/demo8/README.md` at `ea3a689`.
  - A draft model.
  - A local daemon.
  - For consented web paths, an explicit operator consent record.
- **Least input needed**: the `p5` directory at `ea3a689`, with its tree hash.
  Preflight with `git rev-parse ea3a689…:research/deep-research/demo/p5`.
  Also a named local draft model. A missing judge must produce "never ran",
  not "passed".

### drb1 (quality)

- **Runnable input**: none. All 7 `history` paths (`drb/SHA256SUMS`,
  `query.subset.jsonl`, `bars.json`, `score_race.py`, `drb-score.py`,
  `demo9/score-hybrid.json` and `adversarial/pre-registration.md`) are at
  `ea3a689`, which is absent. None is tracked elsewhere.
- **Holdout or scorer**: the scorers, `bars.json`, and the reference and
  competitor reports. These must stay out of retrieval.
- **Missing**:
  - Everything above.
  - Frozen control and candidate binaries.
  - The retrieval snapshot.
  - The judge model and its settings.
  - The per-task budgets.
- **Least input needed**: `drb/query.subset.jsonl`. Preflight with
  `sha256sum drb/query.subset.jsonl` and require
  `149150e44a40f0cbc40bac97262c0edf1a55b631e7c053477e9077127c2d1cd9`. Then
  check that it holds tasks 56, 58, 59, 62, 65, 69, 78, 83, 90 and 95. Then
  check `drb/SHA256SUMS` with `sha256sum -c`.
- **Cost and consent**: scoring is paid and needs operator approval
  (`DONE.md`: "This plan does not authorize paid scoring").

### drb2 (quality)

- **Runnable input**: none. All 5 `history` paths are at `ea3a689`, which is
  absent.
- **Missing**:
  - The external `tasks_and_rubrics.jsonl`. Its provenance and licence are
    undocumented here.
  - A calibrated judge.
  - Candidate and current reports.
  - The Perplexity paired reports.
- **Least input needed**: `drb2/selection.json` and `drb2/vendor/SHA256SUMS`
  from `ea3a689`, plus the external rubric file. Preflight the rubric file
  against `SHA256SUMS`, then confirm that it holds tasks 4, 96, 126, 112, 98,
  114, 70 and 128.
- **Cost, licence and consent**: judge calibration and scoring are paid. The
  rubric licence is unknown. Competitor reports must not enter retrieval.

## Cross-cutting prerequisites

- **Consent**:
  - Any web path or live fetch (IETF, GitHub, Hugging Face, govinfo) needs
    the operator's say-so. This queue forbids downloads.
  - The `svrnmesh/sep-all` and `commonwealth-ai` access grants are the
    operator's to give.
- **Local only**:
  - The QUIC, llama.cpp issue, Enron and SEP texts are to be kept local and
    never republished, per the comments in their own scripts and recipes.
  - The model-read Wessex package came from OpenRouter, a hosted service. A
    local-first rewrite package would need a local reader.
- **Cost**:
  - The SEP fresh read was about $40.
  - DRB-I and DRB-II need paid judges.
  - The Qwen Wessex read and the embeddings need local weights, which are not
    in the tree.
- **Secrets**: `HF_TOKEN` and `GH_TOKEN` are named by the scripts. None was
  read or set in this audit.

## Not done in this audit

- No fetch preflight was run against a remote. The commands above are
  designed to be run after the operator provides the inputs.
- The licence of `commonwealth-ai` was not rechecked, because the repository
  is absent.
- The contents of `upstream/` and of the operator staging directories were
  not inspected. Their absence from the tracked tree is the finding.
