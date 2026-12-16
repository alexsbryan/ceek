# SEP synth eval on CEC: end-to-end plan

**Status: in progress.** Written 2026-10-28 for the operator; revised the same day for the local judge. Decisions are in section 2.

## 1. Objective

Run the 21-question SEP bank in synth mode on CEC. Answers come from a local llama-server running the Qwen3.6 35B MoE. Retrieval is grounded by the atlas, through placed chunk ids. Every fact is judged by a local llama-server running Qwen3.8 27B, with a thinking budget. Both models are used in separate passes on this machine, never loaded together.

The output is one record per question, in the shape of the saved synth baseline. Every fact and every question gets an honest verdict.

**Done when:**
- every question has an answer, the retrieved chunks with their placed ids, the highlights, the strict scores, the source score, and a verdict for each fact (judged yes or no, could-not-judge, or never-ran);
- each run record names the answer model, the judge model, the embed model, the placement version, the family key, the bank hash, the prompt hashes, and the thinking settings;
- one command reproduces the run from the repo;
- the gate plants in section 9 pass.

**Out of scope:**
- parity with the old svrn numbers (this is a new baseline; the old numbers are reference rows only);
- publishing results;
- the essay judge (a later row).

## 2. Decisions

**Recorded:**
- **A.** Evidence is fetched by the placed chunk id. The section id is a fallback only when no placed id exists, and each fallback is counted.
- **B.** The judge is the local Qwen3.8 27B (`Qwen3.8-27B-UD-Q6_K_XL.gguf`), served by llama-server. Changed 2026-10-28 from a DeepSeek judge: the operator asked to end the egress and API questions by using a local model. Every judge call stays on this machine. This is consistent with NORTH_STAR §3, so no exception is needed.
- **C.** Thinking is on with a budget, and the model is forced to close its thinking and answer when the budget runs out. llama-server does this with `--reasoning-budget` and `--reasoning-budget-message`. Applies to both models.
- **D3.** A new crate, `sep-eval`, built as a reusable bench: generic bank, scorers, judge trait, runner and report, with the SEP parts as one adapter. Approved by the operator.

**Withdrawn:**
- **D1 (SEP text to a third party)** and **D2 (DeepSeek model id)** no longer apply, because the judge is local.
- **D4 (judge exception)** no longer applies, because the judge is local.
- DeepSeek was probed on 2026-10-28 and not used. Findings: `reasoning_effort` is accepted (`low`, `high`, `max`), and a `max_tokens` cap hit during reasoning returns empty content with `finish_reason: length`. It has no forced close. The probe's API key appeared in a tool output that day, so the key in `~/.svrnmesh/config.toml` should be rotated.

## 3. Inputs

| Input | Where | Notes |
|---|---|---|
| Bank (21 questions, expected facts and sources) | `commonwealth-ai` `bench/lanes/sep/questions.toml` | ported in step 1 |
| Saved answers and per-fact judge records | `commonwealth-ai` `bench/lanes/sep/baselines/questions-synth/latest.json` (2026-07-06) | 21 rows; used in step 8 |
| Saved retrieval baseline | `…/questions-prod-isolated/latest.json` (2026-08-10, limit 30) | strict fact 0.956, source 0.882 |
| Stored question embeddings | `quality/recall/sep-questions.json` | daemon vectors, query prompt plus EOS; used in step 3 |
| SEP corpus layers | `~/.svrnmesh/indexes/sep/{chunks,documents,embeddings}` | 187,967 chunks |
| Atlases | `~/.svrnmesh/indexes/sep-<slug>/atlas` | 1,771 directories; 1,767 at schema 2.0. Originals are never rewritten |
| Answer model | `Qwen3.6-35B-A3B-UD-MTP-IQ4_NL.gguf` (18.5 GB) | operator-declared; not verified against the May atlas batch |
| Judge model | `Qwen3.8-27B-UD-Q6_K_XL.gguf` (25.9 GB) | pinned by file name and size in every record |
| Embed model | `Qwen3-Embedding-0.6B-Q8_0.gguf` (0.6 GB) | matches the daemon's model in the bench logs |
| llama-server | `/opt/homebrew/bin/llama-server` | must support `--reasoning-budget`, `--reasoning-budget-message`, `--reasoning-format` (confirmed in its help output) |
| Machine | 64 GB RAM | the two large models together come to about 45 GB, so passes run one at a time |

## 4. Components

| Component | Status | Where |
|---|---|---|
| Chat to llama-server (answer and judge) | exists | `oicp-client` `OpenAiPassthrough` |
| Embeddings, with client-side query prompt | exists | `EmbedInputs::Client`, `sovereign-contracts` `engine_config.rs` |
| Hybrid search over the sep corpus | exists | `corpus-index` `CorpusIndex` |
| Atlas grounding (`ground`, `resolve_evidence`) | exists | `corpus-engine-atlas-reader` |
| `[Atlas highlights]` renderer | exists | `corpus-engine-atlas-reader/src/resolve.rs` |
| Evidence fetcher over CorpusIndex | **missing** (only test fixtures exist) | step 5 |
| Placement | exists for one rule; batch family export missing | `corpus-engine/src/enrichment/atlas/resolution_placement.rs` (`place_index_chunks`) |
| Ontology family `ontology/sep-atlas` | **missing** | step 4 |
| Bench core: bank, scorers, judge trait, runner, report | **missing**; new crate `sep-eval` | steps 1, 2, 9, 10 |
| Answer step (prompt, call, reasoning split) | **missing** | step 7 |

## 5. Steps

Each step has a gate. A failed gate stops the next step until the cause is recorded.

### Step 0. Preconditions (no code)
- Answer server: the 35B on port 8080, with `--reasoning-budget 2048 --reasoning-budget-message "<fixed text>" --reasoning-format deepseek`.
- Embed server: the embed model on port 8082, with `--embedding`. It is small enough to run alongside the answer server.
- Judge server: the 27B on port 8081, with the same reasoning flags. It is started only for the judge pass, after the answer server has stopped.
- **Gate:** the flags are confirmed on this build, and the three servers each answer a one-line probe. Written to the run log.

### Step 1. Port the bank
- Create the crate `crates/sep-eval` (D3), and add it to the workspace. It is not listed in `quality/ROLES.toml`, which the roles gate does not check. CEC's own app crates follow the same pattern.
- File: `quality/sep-eval/bank.toml`. Header: `ported from commonwealth-ai bench/lanes/sep/questions.toml@<commit that last changed it>`. The schema is unchanged: `[bank]`, then `[[questions]]` with `id`, `category`, `subject`, `question`, `expected_facts`, `expected_sources`.
- Count the expected facts and record the total. The judge is called once per fact, so this total sets the judge call count.
- **Gate:** 21 questions. Every expected source resolves to a SEP slug in the parquet catalog.

### Step 2. Port the scorers
- Port `keyword_tokens` from `shared/crates/sovereign-contracts/src/eval_bank.rs:398`: alphanumeric runs of three or more characters, lowercased.
- Port the strict matcher (`partition_facts`), the ratio (matched over scorable, `None` when nothing is scorable), and the source matcher. The source matcher uses CEC's `understanding-vocab` `normalize_title`.
- Port the fact-judge prompt verbatim from `score.rs:221-300`.
- **Gate A:** replay the 2026-07-06 answers through the strict answer-fact scorer. The mean must reproduce **0.786** exactly.
- **Gate B (plant):** a fact with no keyword tokens is unscorable, not missing.
- **Gate C (plant):** a judge reply that does not parse is could-not-judge, not no.

### Step 3. Embedding parity
- Embed the 21 questions through the port-8082 embed server, using the query prompt. Compare with the stored vectors in `quality/recall/sep-questions.json`.
- **Bar (proposed):** mean cosine ≥ 0.99 and minimum ≥ 0.98.
- **If it fails, stop.** Check the prompt, the EOS token, and the quantization before continuing.

### Step 4. Placement and the family
- **Placement rule v1.** A quote is placed to a chunk when its canonical form appears verbatim in one chunk of its article. Canonical form: NFKC, zero-width characters removed, curly quotes straightened, whitespace collapsed, case kept. Ellipses split the quote into fragments, and every fragment must appear in that same chunk. Anything else stays unplaced, with a reason recorded.
- Compare this rule with `place_index_chunks`. If they match, reuse it. If not, add a rule row that says what changed.
- **Rule v1 vs `place_index_chunks` (the rule row).** They do not match, and v1 is used for the field atlas. `place_index_chunks` runs inside a build: it maps the evidence's section id to its document and reads the quote from the same build. A field atlas is a finished sibling directory; its section ids name no main-corpus document. Rule v1 anchors the atlas to its article by the sibling slug (`sep-<slug>`), canonicalises with NFKC and folds zero-width characters, curly quotes and whitespace (the old rule does not), splits ellipses and requires every fragment in one chunk, and refuses a quote that appears in several chunks (the old rule picks by document). The old rule is unchanged for the per-article build.
- Build `ontology/sep-atlas` over the 1,767 schema-2.0 atlases with a new `ceek-enrich ontology export-atlases` verb. The key:

| Field | Value |
|---|---|
| ontology version | 2.0 |
| pass | `philosophy_atlas` |
| pass version | commonwealth-ai `5c4752fb…` (inferred upper bound) |
| config hash | pipeline tree `3ce8460d…` (inferred) |
| model | `Qwen3.6-35B-A3B-UD-MTP-IQ4_NL` (declared by the operator, 2026-10-28) |
| evidence fingerprint | computed from the sep chunks layer |

- The four schema-2.5 atlases are excluded and named in the export report. No separate card file is written; the family's key is its footer.
- Restore the family into a scratch data root, so the eval reads `sep-<slug>/atlas` copies. Record checksums of the originals before and after. They must match.
- **Gates:** report the placed and unplaced counts. A checker confirms every placed citation is a canonical substring of its chunk. **Plant 1:** a fragment not in the text must not place. **Plant 2:** a wrong chunk id must fail the checker.

### Step 5. Production evidence fetcher (decision A)
- Implement `EvidenceFetcher` over `CorpusIndex`.
  - Fetch by the placed `index_chunk` when one exists.
  - Fall back to the section id only when no placed id exists. Count each fallback per question.
- **Gate:** fixtures modelled on the existing test fetchers. **Plant:** a ref with no placed id and a section id only is counted as a fallback, never resolved silently.

### Step 6. Retrieval-only run
- Hybrid search, top 30, for each question. Score chunk facts and sources.
- Compare with 0.956 and 0.882.
- **Proposed halt rule:** if the chunk-fact mean differs by more than 0.03, stop before step 7 and explain the difference.

### Step 7. Answer pass (35B)
- Prompt template in a versioned file, `quality/sep-eval/answer_prompt_v1.md`. Contents: the question, the top retrieved passages with their titles and chunk ids, the `[Atlas highlights]` block, and an instruction to answer with citations to those passages.
- Call the 35B on port 8080. The reasoning is split off with `--reasoning-format deepseek`.
- Write one answers file per run. Every answer is stamped with the model file, the flags, and the prompt hash, and the reasoning length and whether the budget was hit.
- An empty answer is recorded as empty. Its facts are scored missing. That is a real result, not a judge failure.
- **Budget check:** if more than 25% of answers hit the budget, raise it once and record that as a new row.
- Stop the answer server before step 9's judge pass starts.

### Step 8. Judge calibration (27B)
- The 27B judge re-judges the 21 saved answers from 2026-07-06, using the same facts.
- Record each fact: the 27B's yes or no, the old local judge's yes or no from the saved file, and whether they agree. Record the could-not-judge count.
- No pass bar. If could-not-judge is above 5% of facts, fix the judge call (the budget, or the output cap) before step 9.

### Step 9. Full run, two passes
- **Answer pass (35B):** step 7 for all 21 questions, one at a time, writing the answers file.
- **Judge pass (27B):** starts only after the answer server has stopped. Reads the answers file and writes each fact's verdict with its evidence.
- Retry a judge call only on a transport error, at most twice. A reply that does not parse is could-not-judge, with no retry.
- Per question, the record includes: answer, retrieved chunks with placed ids, fallback counts, highlights, strict scores, source score, per-fact verdicts, and every stamp listed in section 1.

### Step 10. Report
- Save under `quality/sep-eval/runs/<date>/`.
- Summary: strict answer-fact mean, chunk-fact mean, source mean, judge-fact mean, and counts of judged yes, judged no, could-not-judge, and never-ran.
- Old baselines appear as reference rows, labelled "different pipeline and model".

## 6. Judge spec (decision B)

- **Model:** `Qwen3.8-27B-UD-Q6_K_XL.gguf`, served by llama-server on port 8081. Recorded in every call: file name, file size, and the server's reported model.
- **Client:** `OpenAiPassthrough` at `http://127.0.0.1:8081/v1`. The far end is `Origin` (this machine), so no third-party gate applies.
- **Prompt:** the fact-judge prompt, verbatim from `score.rs`. Its BLAKE3 hash is recorded.
- **Output:** JSON requested in the prompt, with a parser. A reply with no parseable JSON is could-not-judge.
- **Thinking (decision C):** `--reasoning-budget 2048` with `--reasoning-budget-message`, so the model is forced to answer when the budget runs out. The output cap is 512 tokens after the reasoning.
- **Temperature:** 0, as today.
- **Stamp, per call:** model file, reasoning budget, output cap, prompt hash, reasoning length, and whether the budget was hit.

## 7. Answer model spec (decision C)

- llama-server, the 35B: `--reasoning-budget 2048`, `--reasoning-budget-message "<fixed text>"`, `--reasoning-format deepseek`.
- Output cap: 2,048 tokens after the reasoning.
- The budget is a default chosen to fit the old answers, which averaged about 3,180 characters. It is not tuned. Step 7 measures how often the forced close fires.

## 8. Scoring definitions

- **Strict answer-fact:** for each expected fact, all of its keyword tokens appear in the answer, case-insensitive. The ratio is matched divided by (matched plus missing). Unscorable facts are excluded and listed.
- **Chunk-fact:** the same rule, applied to the retrieved chunk text.
- **Source:** each expected source's normalized title is looked up among the retrieved titles.
- **Judge-fact:** each fact gets yes or no, with evidence. Could-not-judge facts are left out of the ratio, and they are counted and listed.
- **Fact verdicts:** judged yes, judged no, could-not-judge, or never-ran. Every fact gets exactly one.
- **No pass threshold.** The eval measures. It does not declare a pass.

## 9. Gate plants

These go in the `cargo xtask gate` row for this eval. Each plant has to be watched failing before the gate counts.

1. A fragment absent from the chunk text must not place (step 4).
2. A wrong chunk id must fail the placement checker (step 4).
3. A ref with no placed id and a section id only is counted as a fallback (step 5).
4. A fact with no keyword tokens is unscorable, not missing (step 2).
5. A judge reply that does not parse is could-not-judge (step 2).
6. An unpinned or unknown judge model refuses to run.
7. The judge pass refuses to run while the answer server is still up, or against a model file other than the pinned 27B.

## 10. Dependencies

- The eval reads placed ids, so it depends on step 4.
- Step 4 depends on the atlas outputs, which exist.
- Nothing depends on the HF publish. The publish comes later, separately.

## 11. Repo rules that apply

- Each ported file carries a provenance header, and each has a `scripts/ports.py` entry.
- No assistant attribution in commits.
- No commit until the operator asks for one.
- The uncommitted `export-layers` changes in `crates/ceek-enrich/src/main.rs` belong to another session. Keep them out of our commits.
- Advisory claims: none held as of this revision.

## 12. Risks

- **Two large models on 64 GB.** The passes run one at a time. A pass that starts while the other server is still up is a plant (gate 7).
- **Judge change.** The 27B judge scores differently from the old local judge. Step 8 shows how much, and the old numbers are reference rows only.
- **Budget behaviour.** The forced close is a llama-server feature. Step 7 and step 8 measure how often it fires.
- **Placement rate.** Verbatim placement is expected to be well under the old alnum estimate of 48%. Facts without placed evidence are reported, not hidden.
- **Atlas provenance.** The pass version, config hash, and model are inferred, so the family card says so.
- **Section fallback.** SEP chunk text has no section markers, so the fallback will mostly find nothing. It is counted, not papered over.
- **Speed.** Two large models in sequence, one GPU, 21 questions, and 159 judge calls per pass (one per expected fact). Expect hours.
- **Secret hygiene.** The DeepSeek key in `~/.svrnmesh/config.toml` appeared in a tool output on 2026-10-28. Rotate it.

## 13. Order

0 → 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → 9 → 10

**Status (2026-10-29).**
- Step 1 passed. The bank is ported (21 questions, 159 expected facts, 66 expected sources). All 66 sources are exact SEP catalog slugs.
- Step 2 partly passed. Gate A: the replay reproduces the saved fact lists for 21 of 21 rows, and the mean is 0.7858, which rounds to 0.786. Gate B passed as a unit test. Gate C needs the judge and is owed to step 8. The replay gate was watched failing on a planted disagreement, and it exits 1 and names the row.
- Step 4 passed. `ontology/sep-atlas` holds 447,329 records over the 1,767 schema-2.0 atlases; 148,129 placed (33.1%) and 299,200 unplaced (117,150 no evidence, 45,262 no quote, 126,926 quote in no chunk, 9,862 quote in several chunks). The four schema-2.5 atlases are excluded and named (`sep-abner-burgos`, `sep-kant`, `sep-kant-transcendental-idealism`, `sep-span`). The key is `2.0 / philosophy_atlas / 5c4752fb09e79507e062837c982b9760c93d6554 / 3ce8460ddcd8ffeff00d2da537c9390442cad418 / Qwen3.6-35B-A3B-UD-MTP-IQ4_NL`, with the chunks-layer fingerprint. The checker resolves 148,129 of 148,129 placed citations. `ontology restore` reproduces 447,329 records into the scratch records store. The originals' checksum was `36ec91e7…` before and after. Plant 1 (a fragment absent from the text) and plant 2 (a wrong chunk id) were both watched failing. The scratch copies of three atlases were stale schema-2.0 versions of the originals' 2.5; they were refreshed from the originals before the family was built, so the run did not silently use older data.
- Step 5 passed. `IndexFetcher` (`corpus-engine-atlas-reader/src/index_fetcher.rs`) implements `EvidenceFetcher` over `CorpusIndex`: `by_row` re-acquires the placed id through `acquire_chunks`, and `by_search` embeds the query and runs the corpus's hybrid search for the section fallback. `resolve_evidence` counts the fallback on `section_searched`. The plant (a section-only ref with no placed id) was watched failing when the counter was removed.
- Step 6 passed. `sep-eval retrieval` ran hybrid search top 30 for the 21 questions over the HF 2026-09-09 rebuild, using the stored daemon query vectors (`quality/recall/sep-questions.json`). Fact mean 0.9692 against the baseline's 0.9560 (+0.0132, inside the 0.03 halt rule); source mean 0.8444 against 0.8820 (-0.0376). The source drop is the new corpus and retrieval, not the scorer: the old 2026-08-10 baseline retrieved the plain `locke` entry where this run retrieves `locke-personal-identity`, and `kant` where it retrieves `kant-hume-causality`/`kant-transcendental`; the fact mean moved up, not down. No halt; the run record is `quality/sep-eval/runs/2026-10-29/retrieval.json`. Step 3's embed-server parity is still owed; this run used the stored daemon vectors, which is what the old baseline used.
- Step 7 passed. `sep-eval answer` wrote two budget rows. At 2,048 reasoning tokens, 21/21 answers hit the forced close; the plan's check raised it once to 4,096, where 6/21 (28.6%) hit. The raised row is the one judged. Answers are 2,062–3,608 characters (mean 2,854), all non-empty. The prompt is `quality/sep-eval/answer_prompt_v1.md` (sha256 `fb0ae699…`), and every answer stamps the model file, the flags, the template and rendered-prompt hashes, the reasoning length and the budget hit. The server's `max_tokens` is 6,144: 4,096 for the reasoning and 2,048 after it, as §7's cap requires.
- Step 8 passed. The 27B re-judged the 2026-07-06 answers: 159 facts, 141 agree with the old local judge, 17 disagree, 1 could-not-judge (0.6%, under the 5% fix line). The judge prompt is the commonwealth-ai fact-judge prompt verbatim (sha256 `d099cb89…`). The 27B writes `present` as a boolean; the parser accepts boolean and `"yes"`/`"no"` and still treats a reply with no parseable JSON as could-not-judge.
- Step 9 passed. The full run judged the 4,096 answers: 148 judged yes, 11 judged no, 0 could-not-judge, 0 never-ran. Each question's record carries the answer, the retrieved chunks with their ids, the highlights, the strict answer score, the chunk-fact score, the source score, the per-fact verdicts with evidence, and every stamp. The highlights are the family's placed records on the retrieved chunks, so the section-fallback count is 0.
- Step 10 passed. `quality/sep-eval/runs/2026-10-29/report.md` carries the summary and the reference rows, labelled different pipeline and model: strict 0.7671 (old synth 0.7858), chunk 0.9692 (old retrieval 0.9563), source 0.8444 (old retrieval 0.8817; old synth 0.7627), judge 0.9312 (old synth 0.9158). The run files are beside it.
- §9's plants are all watched failing: 1 and 2 in step 4, 3 in step 5, 4 and 5 in the `sep-eval` scorer and judge tests, 6 and 7 in the judge guards (an unpinned model refuses; the judge refuses while the answer server is up).
- The sep-eval ports are in `scripts/ports.py`; `bank.toml` and `score.rs` carry their provenance lines and reasons in the files (the diff checker covers `.rs` pairs only). `cargo doc -p sep-eval --no-deps` has no sep-eval warnings; the remaining `missing_docs` warnings are `oicp-types`'.
- Step 3 passed. The Q8_0 embed model on port 8082 (`Qwen3-Embedding-0.6B-Q8_0.gguf`, `--embedding`, 1024-d) reproduced the 21 stored question vectors at mean cosine **0.996207**, minimum **0.994453**, against the proposed 0.99/0.98 bar (`scripts/sep_embed_parity.py`, record `quality/sep-eval/runs/2026-10-29/embedding-parity.json`). The input is the stored query prompt + text + EOS; without the EOS the first question drops to 0.9898, and the raw text to 0.9241, so the EOS is load-bearing. The daemon's own 50564 server (the 1.1G `qwen-embedding-0.6b.gguf`) gives 0.99653/0.99453 for reference. The run itself used the stored vectors, as the old baseline did.
- Step 0 fully confirmed. `--reasoning-budget`, `--reasoning-budget-message` and `--reasoning-format` appear in this llama-server's help; `--embedding` is confirmed by the 8082 server's health and its 1024-d embeddings.
