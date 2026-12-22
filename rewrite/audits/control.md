# How the current ceek runs the control arm

Row `REVIEW-control`. This audit traces how the pinned current engine runs one
deep-research task: the command, where its searches and fetches come from, the
final report and the usage record. It maps every equal-budget limit in
`quality/rewrite/DONE.md` either to the line that enforces it or to the
external bound `quality/rewrite/flight.py` must supply. It gives no case
credit. Nothing in the original engine was changed.

The control is the root workspace's `ceek` at
`35b662887184968bb5b758c2eef0f07b1211f9bf`, run as `ceek dr deep-research`.
The control is **not** the rewrite's `rewrite/crates/ceek`, even though that
binary is also named `ceek`, and it is not anything the Eutropia queue
produces. `flight.py` must take each binary by an explicit path and SHA-256
and never look either one up on `PATH`.

## Commands run and what they showed

All commands were run from the repository root at
`319d754177049cc2859bad7b35984a0a1e1be0e9`.

| Command | Result |
| --- | --- |
| `sed -n 1,9p quality/rewrite/acceptance.toml` | `ceek = "35b662887184968bb5b758c2eef0f07b1211f9bf"`. `history = "ea3a689…"` in `commonwealth-ai`. |
| `git cat-file -t 35b6628…` | `commit`. `git log -1` gives `2026-12-20 23:22:46 -0800 Version 0.1.2`. |
| `git merge-base --is-ancestor 35b6628… HEAD` | exit 0. The control is an ancestor of this lane. |
| `git rev-parse HEAD:crates 35b6628…:crates` | Both are `19ebe899101b4e7a1bdee1c0ed2a998d96710b07`. |
| `git rev-parse HEAD:Cargo.lock 35b6628…:Cargo.lock` | Both are `c69cac28d7b7acded2629485269c745148de5fe2`. |
| `git diff --stat 35b6628… HEAD -- crates/ Cargo.toml Cargo.lock rust-toolchain.toml` | Empty. The engine source in this lane is the control's source byte for byte, so the line references below hold at the pin. |
| `cargo build --locked -p ceek` | `Finished dev profile`, 2 min 50 s. The control's command line builds. |
| `cargo test --locked -p dr-core --lib -- deep_research::tests::checkpoint_round_trips_with_the_invariant deep_research::tests::resume_continues_at_n_plus_one_with_ledger_continuity deep_research::tests::resume_refuses_a_tampered_checkpoint deep_research::tests::resume_refuses_a_mismatched_config deep_research::tests::start_journals_the_budget_ledger_only_inside_the_run_dir deep_research::tests::start_and_resume_refuse_a_judge_that_serves_off_this_machine deep_research::budget::` | `11 passed; 0 failed`. |
| `cargo test --locked -p dr-core --lib -- call_cap` | `a_claim_past_the_call_cap_is_never_ran_and_named ... ok`, 1 passed. |
| `cargo test --locked -p sovereign-core --lib -- deep_research::launch::` | 5 passed, including `the_launch_refuses_an_undeclared_judge_and_admits_a_declared_loopback_one` and `write_race_render_produces_the_clean_page_from_a_run_dir`. |

### Synthetic report (offline, in-process)

`checkpoint_round_trips_with_the_invariant` and
`resume_continues_at_n_plus_one_with_ledger_continuity`
(`crates/dr-core/src/deep_research/mod.rs:4535`, `:4579`) each fly one
synthetic task to a terminal state through the pinned loop, `run`. The run
root is a disposable `std::env::temp_dir()` directory, which the test deletes
afterwards. The fake task uses:

- a one-hit `MockBackendImpl` deck, `https://gym.example/resume-city`, with a
  synthetic Gini sentence;
- a scripted draft surface;
- `NoProvider`;
- `web_search_allowance = 40`, `web_fetch_allowance = 40`, `max_rounds = 3`.

The tests read back `manifest.json` (rounds contiguous `1..=n`),
`checkpoint.json` (`written_after_round == rounds.len()`) and
`budget-ledger.json`. After an interruption and resume, spending never goes
down and the remaining allowance never goes up. `simulate_kill` (`:4505`)
names `manifest.json`, `verdict-set.json` and `report.md` as the terminal
artifacts a completed flight leaves. This shows the loop, the ledger and the
artifacts work offline. It is not a model run and it scores nothing.

### Refusals observed

- **The model service's location is undeclared.**
  `the_launch_refuses_an_undeclared_judge_and_admits_a_declared_loopback_one`
  (`crates/sovereign-core/src/deep_research/launch.rs:690`) and
  `start_and_resume_refuse_a_judge_that_serves_off_this_machine`
  (`mod.rs:4952`) both pass. A run whose judge is undeclared or not on this
  machine is refused before anything is written.
- **The checkpoint was tampered with or its configuration changed.**
  `resume_refuses_a_tampered_checkpoint` and
  `resume_refuses_a_mismatched_config` pass. So do the four `budget::restore_*`
  tests, which cover a tampered ledger, a foreign ledger and a missing journal.

### CLI rehearsal: not run in this session

I tried to rehearse from the command line against a fake loopback model
service. The setup was a disposable root under `/tmp`, a `config.toml` naming
`fake-draft` and `fake-embed` at `127.0.0.1:47311`, and a two-page synthetic
deck. I started the fake server. This session's permissions then refused every
run of the built binary: `target/debug/ceek dr deep-research --help`, the same
call with environment variables, and `cargo run -p ceek -- dr …`. The server
logged no requests, and I stopped it. **No CLI run happened, so no CLI verdict
is recorded.**

The deck I wrote also used `[[hits]]`. `Deck::load` would have refused it,
because the tables are singular: `[[hit]]`, `[[fail]]`, `[[corpus]]`
(`crates/dr-core/src/deep_research/gym.rs:362-376`, `deny_unknown_fields`).
The supervisor command below uses the correct form.

## The control's command, traced

```text
ceek dr deep-research "<question>" [--run-dir DIR] [--max-rounds N] [--search N]
    [--fetch N] [--max-calls N] [--backend auto|mock] [--mock-deck DIR]
    [--search-source mock|corpus|web] [--corpora id1,id2]
    [--consent public-web|peer|personal] [--code-set-k N] [--eps-quota F]
    [--resume DIR]
```

1. **Entry.** `crates/ceek/src/main.rs:16-19` sends `dr …` to
   `sovereign_core::dr_cli::run`, the same function as the `dr` binary
   (`crates/sovereign-core/src/bin/dr.rs`). Any verb other than `deep-research`
   exits 2 (`crates/sovereign-core/src/dr_cli.rs:35-40`).
2. **Arguments and launch refusals.** These are in
   `crates/sovereign-core/src/deep_research_cmd.rs`:

   | Case | Line | Result |
   | --- | --- | --- |
   | Defaults | 74, 94-95 | `--max-rounds 3`, `--search 20`, `--fetch 100`. With no `--max-calls` there is no call cap. |
   | Backend other than `auto` or `mock` | 262 | exit 1 |
   | `mock` without a deck, or a deck without `mock` | 266-273 | exit 1 |
   | `corpus` without `--corpora` | 278 | exit 1 |
   | A source that needs to send queries to the web but has no `--consent` | 296-307 | exit 2, before any run directory exists |

3. **Model service.** `launch::daemon_targets` (`launch.rs:126-145`) reads
   `<data root>/config.toml`. The file stems of `[models] primary` and `embed`
   become the model ids. The endpoint is `SOVEREIGN_DAEMON_URL`, otherwise
   localhost at `client_port`. The data root is `SVRNMESH_DATA_DIR`, else
   `SOVEREIGN_DATA_DIR`, else `~/.svrnmesh`
   (`crates/sovereign-contracts/src/rebrand.rs:126-127`).
   - `judged_provider` (`launch.rs:183-229`) requires
     `SOVEREIGN_DR_MODEL_LOCUS`. `on_this_machine` is the only value whose
     judge the run admits.
   - `SOVEREIGN_DR_EMBED_URL` names a separate embedding service.
   - One model id serves both the slow and fast slots
     (`crates/oicp-client/src/lib.rs:1331`). The slot routing in
     `deep_research/port.rs:1197-1232` changes only the request shape.
   - The writer samples at temperature 0.3–0.4 unless
     `SOVEREIGN_DR_PIN_SAMPLING=1` (`port.rs:1143-1176`). The judge is pinned
     greedy. The verb has no seed flag.
4. **Search and fetch inputs.** `deep_research/port.rs:1240-1277` builds the
   port:

   | Port | Source of hits and pages | Recorded backend |
   | --- | --- | --- |
   | `--backend mock --mock-deck DIR` | `deck.toml` plus body files. Search is term-ranked over each hit's surface (`gym.rs`). | `mock` |
   | `--search-source corpus --corpora …` on `--backend auto` | LanceDB indexes under `<data root>/indexes/<id>`. Searched locally with no consent needed. | as configured |
   | `--search-source web --consent …` | The live web. The `[search]` section and `SVRNMESH_TAVILY_API_KEY` choose the backend; DuckDuckGo is always available (`port.rs:131-188`). | as configured |

   - The live web is not a frozen snapshot.
   - `--backend mock --search-source corpus` is refused (`port.rs:1252-1267`).
   - The mock deck answers searches and fetches only. The drafting and judging
     still go to the real model service (`MockDraftSurface::Delegated`).
5. **Loop.** `dr_core::deep_research::run`. Round 1 first surveys the named
   corpora (`mod.rs:2236-2260`, `estate.rs:374-412`). Each round then forms
   queries, searches through the spend decider, triages, fetches through the
   decider and drafts. Every round writes these files to the run directory:
   - `charter.json`
   - `checkpoint.json`
   - `budget-ledger.json`
   - `survey-1.json`
   - `fetch-list-N.json`
   - `skip-ledger-N.json`
   - `evidence-window-N.json`
   - `gap-list-N.json`
   - `draft-N.json`
   - `source-registry.json`
   - `compose-input.json`
6. **Final report.** The loop writes `manifest.json`, `verdict-set.json`
   (claims marked passed, failed, could not judge or never ran) and
   `report.md` (`mod.rs:2121`, `:2183`, `:2947`). `launch::close`
   (`launch.rs:422-429`) then does two things:
   - It ingests the fetched evidence into
     `<data root>/indexes/dr-estate-<run_id>`. This calls the embedding
     service. If embedding fails, the cache is skipped and named on stderr.
   - It writes `render-race.md`, "the clean RACE article page" (`:625-672`).
     Failure to write it fails the verb.

   The run directory is `<--run-dir>/dr-<unix seconds>`. Stdout prints the
   terminal state, the report path, rounds, searches and fetched sources.
7. **Usage record.** The data comes from three places:
   - **`budget-ledger.json`** (`icd.rs:654`) holds the allowance, the journal
     entries and the spent and remaining counts for `web-search:<key>` and
     `web-fetch:pages`.
   - **`manifest.json`** has `rounds[].search_calls`, `rounds[].fetched`,
     `sources.fetched` and `sources.failed`, `budget.spent` and
     `budget.remaining`, `not_covered`, and `terminal_state`.
   - **Model calls** appear only on stderr, as one line after the run:
     `dr: model calls {"chat_calls","chat_failed","prompt_tokens","completion_tokens","embed_calls","embed_failed","by_stage":{…}}`
     (`dr_cli.rs:24-33`, `dr_provider.rs:137-217`). It is not written to the
     run directory. Tokens are whatever the service reports in `usage`. A
     failed call adds none.

## Equal-budget limits: where each is enforced

| Limit | Control flag | Enforced by the control? | What `flight.py` must supply |
| --- | --- | --- | --- |
| Searches | `--search N` | **Yes, hard.** `RunConfig.web_search_allowance` becomes `charter.budget.web_search_queries`. `SpendDecider` (`budget.rs`, seeded at `mod.rs:1410`) refuses past it at `search.rs:138`. Each round gets a share (`round_allowance_cap`, `mod.rs:2588`). Every decision is journaled to `budget-ledger.json`. | Pass `N` explicitly, because the default is 20. **Exception:** the round-1 survey runs up to two queries with 8 hits each against `--corpora` without spending this allowance. Either run with no `--corpora`, or count `survey-1.json` queries against the budget and treat them as a breach when over. |
| Fetches | `--fetch N` | **Yes, hard.** `web-fetch:pages` is checked at `fetch.rs:381`, with a per-round share at `mod.rs:2667`. | Pass `N` explicitly, because the default is 100. Survey hits enter the evidence window without a fetch spend (`estate_window`, `mod.rs:1842`). The same corpus rule applies as for searches. |
| Rounds | `--max-rounds N` | **Yes, hard.** The loop is `for round in first_round..=max_rounds` (`mod.rs:2229`). | Pass `N` explicitly, because the default is 3. |
| Model calls | `--max-calls N` | **Soft only.** When the cap is reached, the remaining claims are recorded as never ran (`mod.rs:120-176`). The writer's calls "are counted but never cut". | Treat `chat_calls` from the stderr line as the measured value. Count a value over the bound as a budget breach, never as a pass. |
| Tokens | none | **No.** Tokens are only metered. | Enforce at the model-service boundary, for example with a counting loopback proxy that refuses past the task's limit. Read `prompt_tokens + completion_tokens` from the stderr line and cross-check them against the proxy. If `chat_calls > 0` and tokens are 0, the service did not report usage: the token budget is could not judge. |
| Time | none | **No run deadline.** Model HTTP calls time out at 1800 s (`oicp-client/src/lib.rs:272`). The web search client times out at 30 s (`sovereign-contracts/src/egress.rs:318`). The loop retries shed (503) replies after a backoff (`port.rs:1087-1101`). | Set a per-task wall-clock limit, kill the process group when it expires, and record `wall_s`. A killed task is incomplete. Its run directory can be resumed with bare `--resume DIR` (the budget stays frozen). The two stderr meter lines must then be added together, because the meter is per process. |
| Spend | none | **No cost accounting.** | Compute spend from the measured tokens at a price frozen before either arm runs, or record 0 for a local service, stating that. Count a breach against the frozen cap. |
| Models and judge | `config.toml` stems, `SOVEREIGN_DAEMON_URL`, `SOVEREIGN_DR_EMBED_URL`, `SOVEREIGN_DR_MODEL_LOCUS` | The service is named and the judge must be on this machine. The control cannot detect a service that swaps its weights under the same name. | Freeze the served model ids and the weight digests. Use one service for both arms. Declaring a forwarding loopback proxy as `on_this_machine` would be a false declaration and is the operator's decision. |
| Sampling and seed | `SOVEREIGN_DR_PIN_SAMPLING` | Pinned greedy when set. There is no seed. | Freeze the setting, and record that the writer is unpinned unless it is set. |
| Tool access and retrieval snapshot | `--backend mock --mock-deck DIR`, or `--search-source corpus --corpora id` | The deck is loaded at launch and its directory is recorded in `resume-input.json`. Corpus indexes are read from the data root. | Give each task a **fresh data root**, because `close` writes `dr-estate-<run_id>` into it. Copy the corpus index in rather than linking it, as `scripts/dr-local.sh` at the pin does. Keep the deck directory read-only. Do not use `--search-source web` for a matched pair, because it is not a snapshot. Keep rubrics, references and competitor reports out of the deck and out of the indexes. |
| Run isolation | `HOME`, `SVRNMESH_DATA_DIR` | Not enforced: an unset data root falls back to `~/.svrnmesh`. | Run with `env -i`, setting `HOME` and `SVRNMESH_DATA_DIR` to the task's disposable directories. |

On the candidate side, the rewrite's plan fields `searches`, `fetches` and
`rounds` (`rewrite/README.md`) correspond to `--search`, `--fetch` and
`--max-rounds`. Pass the same three numbers to both arms.

## Prerequisites this lane does not have

- **Running the binary.** This session's permissions refused it (see above).
- **DRB task prompts.** These are `drb/query.subset.jsonl`
  (`149150e4…d1cd9`) and the DRB-II rubric file. They live at
  `commonwealth-ai@ea3a689`, which is absent (`rewrite/audits/inputs.md`).
  - The historical control flags and per-task budgets for the DRB flights
    are also only in that history. The control tree carries no DRB flight
    recipe: `git grep -i drb 35b6628 -- docs/EVIDENCE_LEDGER.md docs/LIVE_INVENTORY.md`
    is empty.
- **Models.** A local chat model service and an embedding model, both named
  and digest-pinned.
- **Retrieval snapshot.** A frozen snapshot shared by both arms, as a deck or
  a corpus index.
- **Scorers and judge.** The scorers and a calibrated judge. Paid scoring is
  not authorized by `DONE.md`.

## Supervisor commands

These are for an authorized run outside worker sessions.

**Build the frozen control** from a clean copy of the pin, never from this
lane:

```sh
git worktree add --detach "$CONTROL_SRC" 35b662887184968bb5b758c2eef0f07b1211f9bf
(cd "$CONTROL_SRC" && cargo build --locked --release -p ceek)
shasum -a 256 "$CONTROL_SRC/target/release/ceek"   # record as the control hash
```

**Offline rehearsal**, with no network and a synthetic deck:

1. Start any loopback OpenAI-compatible stand-in that answers
   `/v1/chat/completions` (with `usage`) and `/v1/embeddings` on
   `127.0.0.1:$PORT`.
2. Create `$T/data/config.toml`:

   ```toml
   mcp_servers = []

   [models]
   primary = "/r/fake-draft.gguf"
   embed = "/r/fake-embed.gguf"

   [daemon]
   loopback = "owner"
   client_port = $PORT
   ```

3. Create `$T/deck/deck.toml`:

   ```toml
   version = 1

   [[hit]]
   match = ["larkhall", "ferry"]
   url = "https://synthetic.test/larkhall-ferry"
   title = "The Larkhall ferry"
   snippet = "The Larkhall ferry began service in 1911."
   body = "ferry.md"
   ```

   Write a non-empty `$T/deck/ferry.md` beside it.

4. Run:

   ```sh
   env -i PATH=/usr/bin:/bin HOME="$T/home" SVRNMESH_DATA_DIR="$T/data" \
     SOVEREIGN_DAEMON_URL="http://127.0.0.1:$PORT" SOVEREIGN_DR_MODEL_LOCUS=on_this_machine \
     "$CONTROL_BIN" dr deep-research "When did the Larkhall ferry begin service?" \
     --backend mock --mock-deck "$T/deck" --run-dir "$T/runs" \
     --max-rounds 2 --search 4 --fetch 4 --max-calls 40 > "$T/dr.out" 2> "$T/dr.err"
   ```

5. Expect:
   - exit 0;
   - `report.md`, `render-race.md`, `verdict-set.json`, `manifest.json` and
     `budget-ledger.json` under `$T/runs/dr-*/`;
   - `spent` no greater than 4 searches and 4 fetches;
   - a `dr: model calls` line on stderr.
6. **Refusal check.** Run the same command without
   `SOVEREIGN_DR_MODEL_LOCUS`. It must refuse and name the variable, with no
   `dr-*` directory created. Then run `--search-source web` without
   `--consent`. It must exit 2.

**A matched DRB control task** is the same command with:

- the registered prompt;
- the frozen snapshot, as `--mock-deck`, or as a copied index with
  `--search-source corpus --corpora`;
- the frozen `--max-rounds`, `--search`, `--fetch` and `--max-calls`;
- the frozen model service;
- a fresh `$T` per task.

`flight.py` adds the per-task wall-clock kill, the token and spend bounds, and
captures `dr.err`. Which file is graded, `report.md` or `render-race.md`, must
be fixed before either arm runs. The historical choice is part of the missing
history.

## Not done in this audit

- No CLI run of the control, for the reason given above.
- No model, network, DRB input or scorer was used.
- No binary hash was recorded: running `shasum` on the lane's debug build was
  also refused. That build is not a frozen control artifact anyway.
