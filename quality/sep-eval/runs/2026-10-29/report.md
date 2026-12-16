# SEP synth eval — 2026-10-29

A new baseline on CEC. **Not parity**: the corpus is the HF 2026-09-09
rebuild, the answer model and judge are local, and the retrieval runs on the
converted index. The 2026-07-06 and 2026-08-10 rows are reference only
(different pipeline and model).

## Result

| measure | this run | reference (different pipeline and model) |
|---|---|---|
| strict answer-fact mean | **0.7671** | 0.7858 (2026-07-06 synth) |
| chunk-fact mean | **0.9692** | 0.9563 (2026-08-10 retrieval) |
| source mean | **0.8444** | 0.8817 (2026-08-10 retrieval); 0.7627 (2026-07-06 synth) |
| judge-fact mean | **0.9312** | 0.9158 (2026-07-06 synth, old local judge) |

Facts: 159. Judged yes **148**, judged no **11**, could-not-judge **0**,
never-ran **0**.

The strict mean is 0.0187 below the old synth row; the judge and source means
are above it. The chunk-fact mean is 0.0132 above the old retrieval row. No
pass threshold is applied (plan §8).

## Ontology ablation

Same retrieval, writer, judge and budget; the only change is the
`[Atlas highlights]` block.

| measure | atlas | chunks-only | closed-book |
|---|---|---|---|
| strict answer-fact mean | 0.7671 | 0.7960 | **0.8357** |
| chunk-fact mean | 0.9692 | 0.9692 | n/a |
| source mean | 0.8444 | 0.8444 | n/a |
| judge-fact mean | 0.9312 | 0.9193 | **0.9388** |
| judged yes / no | 148 / 11 | 146 / 13 | 150 / 9 |
| budget hits | 6 / 21 | 8 / 21 | 0 / 21 |

The atlas-vs-chunks-only run does not show a clear gain, and the paired 95%
bootstrap intervals include zero: strict +0.0289 [−0.0111, +0.0757], judge
−0.0119 [−0.0374, +0.0136]. The chunks-only arm hit the reasoning budget
twice as often, a confound.

The closed-book arm is the pre-training floor, and it is higher than both:
strict 0.8357 (vs 0.7671 atlas; +0.0686, CI [+0.0137, +0.1283]) and judge
0.9388 (vs 0.9312; interval includes zero). The 35B answers this canonical
bank from memory at least as well as with the corpus. The bank is
pre-training-saturated; the result is not a verdict on ontology in general.

The 4B writer (weaker pre-training, same bank and judge):

| measure | closed-book | chunks-only | atlas |
|---|---|---|---|
| strict | 0.6938 | 0.7402 | 0.7453 |
| judge | 0.8761 | 0.9076 | 0.8959 |
| judged yes / no | 140 / 19 | 142 / 15 | 139 / 16 |
| could-not-judge | 0 | 2 | 4 |

The retrieval helps the 4B (chunks − closed: judge +0.0315, strict +0.0464;
intervals include zero); the atlas's marginal over chunks is +0.0051 strict
and −0.0117 judge (intervals include zero). The weaker writer shows the
retrieval's value, not the ontology's.

The obscure bank (`summarize_obscure.toml`, six specialist summaries, 60
facts) flips the result: closed-book strict 0.8000 / judge 0.9000 (54/6),
chunks-only 0.6500 / 0.7333 (44/16), atlas 0.6333 / 0.7667 (46/14). The
closed-book is significantly better than both grounded arms (judge +0.1667
vs chunks, CI [+0.0500, +0.2667]; +0.1333 vs atlas, CI [+0.0667, +0.1833]).
The chunks carry only 0.7667 of the facts, and the grounded prompt's "use
only the passages" overrides the model's knowledge. The atlas's marginal
over chunks is not significant. The "obscure" bank is not obscure to the
35B; its facts are canonical.

The hybrid prompt (passages where they help, own knowledge otherwise) on
the same bank: chunks-only 0.6833 / 0.8481 (50/9/1), atlas 0.6833 / 0.8333
(50/10/0). The hybrid recovers much of the gap (+0.1148 judge over the "use
only" chunks, CI [+0.0333, +0.2111]; +0.0667 over the "use only" atlas, CI
[+0.0333, +0.1000]). The closed-book is still significantly better (hybrid
chunks −0.0519, CI [−0.0852, −0.0167]; hybrid atlas −0.0667, CI [−0.1000,
−0.0333]); the chunks' 0.7667 coverage is the limit. The atlas's marginal
over chunks is not positive (−0.0148, CI includes zero).

## Run

- **Bank:** `quality/sep-eval/bank.toml`; 21 questions, 159 expected facts, 66
  expected sources; sha256 `d75c212d63fb1564844ab67d0b913e2ddf515c5977294fdd36a764399e0971d6`.
- **Corpus:** `sep` at `/tmp/sep-hf-data/indexes/sep`; 182,515 documents,
  187,967 chunks, 187,777 vectors (f32), 132,443,874 text bytes.
- **Retrieval:** hybrid search top 30 with the stored daemon query vectors
  (`quality/recall/sep-questions.json`; embed model `qwen-embedding-0.6b`,
  query prompt plus EOS). Step 3's embed-server parity passed after the run:
  the Q8_0 model on 8082 reproduces the 21 stored vectors at mean cosine
  0.996207 and minimum 0.994453 (bar 0.99/0.98); the run itself used the
  stored vectors, as the old baseline did.
- **Field atlas:** `ontology/sep-atlas`, 447,329 records over the 1,767
  schema-2.0 atlases; 148,129 placed (33.1%). Key: ontology `2.0`, pass
  `philosophy_atlas`, pass version
  `5c4752fb09e79507e062837c982b9760c93d6554`, config
  `3ce8460ddcd8ffeff00d2da537c9390442cad418`, model
  `Qwen3.6-35B-A3B-UD-MTP-IQ4_NL`, chunks fingerprint
  `a48c74645a916723da2ff15e142e48b59d945dcb96f39ab1a571eac946a805a1`.
  The four schema-2.5 atlases are excluded by name.
- **Highlights:** the family's placed records on the retrieved chunks, in the
  atlas reader's `[Atlas highlights]` shape. Every highlight is placed, so the
  section-fallback count is **0**.
- **Answer model:** `Qwen3.6-35B-A3B-UD-MTP-IQ4_NL.gguf`
  (18,536,192,288 bytes), llama-server on 8080, `--reasoning-budget 4096`,
  `--reasoning-budget-message "The thinking budget is exhausted. Close the
  thinking and answer now."`, `--reasoning-format deepseek`, temperature 0,
  `max_tokens 6144` (2,048 after the reasoning), top 30 passages. Prompt
  `quality/sep-eval/answer_prompt_v1.md`, sha256
  `fb0ae6997593fb56e8b69269ecac1b3016a6c328b1c80370c044da24a18cc281`.
- **Judge model:** `Qwen3.8-27B-UD-Q6_K_XL.gguf` (25,924,152,384 bytes),
  llama-server on 8081, `--reasoning-budget 2048`, the same budget message and
  reasoning format, temperature 0, `max_tokens 2560` (512 after the reasoning).
  Prompt: the commonwealth-ai fact-judge prompt verbatim, sha256
  `d099cb896655b3347fa53364c2c7055e4b44b6e99a491f9394458e2c8a023a6d`.
- **Budget rows:** 2,048 → 21/21 answers hit the budget; raised once to 4,096
  → 6/21 (28.6%). The raised row is the one judged. Answers are 2,062–3,608
  characters (mean 2,854); every answer is non-empty.
- **Judge calibration** (2026-07-06 answers): 159 facts, 141 agree, 17
  disagree, 1 could-not-judge (0.6%). The 27B reads some facts stricter
  (`metaphysical possibility`, `memory criterion`, `Reid`, `Foot`, `Thomson`)
  and some looser (`ergon`, `eudaimonia`, `MacIntyre`, `practice`, `tradition`)
  than the old judge. No pass bar.

## Files

| file | what |
|---|---|
| `retrieval.json` | retrieval-only run (step 6) |
| `answers-budget-2048.json` | first answer pass (21/21 budget hits) |
| `answers-budget-4096.json` | raised answer pass (judged) |
| `judge-calibration.json` | 27B on the 2026-07-06 answers (step 8) |
| `judge-full.json` | full run: answers, retrieved chunk ids, highlights, strict/chunk/source scores, per-fact verdicts (step 9) |
| `answers-chunks-only-4096.json` | the ablation's chunks-only answer pass |
| `judge-chunks-only.json` | the ablation's judged chunks-only answers |
| `answers-4b-*.json` | the 4B writer's three arms |
| `judge-4b-*.json` | the 4B arms' judged answers |
| `obscure-retrieval.json` | the obscure bank's retrieval |
| `answers-obscure-35b-*.json` | the obscure bank's 35B arms |
| `judge-obscure-35b-*.json` | the obscure bank's judged 35B arms |
| `answers-obscure-35b-hybrid-*.json` | the hybrid-prompt arms |
| `judge-obscure-35b-hybrid-*.json` | the hybrid arms' judged answers |
| `embedding-parity.json` | the 21 stored vectors against the 8082 embed server (step 3) |

## Reproduce

The servers are started and stopped by hand (plan §0 and §7); the three
`sep-eval` commands are the run.

```sh
# 1. retrieval
target/release/sep-eval retrieval \
  --bank quality/sep-eval/bank.toml \
  --vectors quality/recall/sep-questions.json \
  --indexes /tmp/sep-hf-data/indexes --corpus sep --limit 30 \
  --out quality/sep-eval/runs/2026-10-29/retrieval.json

# 2. answer pass (35B on 8080, --reasoning-budget 4096)
target/release/sep-eval answer \
  --bank quality/sep-eval/bank.toml \
  --retrieval quality/sep-eval/runs/2026-10-29/retrieval.json \
  --atlas /tmp/sep-hf-data/indexes/sep --family sep-atlas \
  --endpoint http://127.0.0.1:8080/v1 \
  --model-file "$SEP_ANSWER_MODEL" \
  --prompt quality/sep-eval/answer_prompt_v1.md \
  --reasoning-budget 4096 --max-tokens 6144 \
  --out quality/sep-eval/runs/2026-10-29/answers-budget-4096.json

# 3. stop the answer server; start the 27B on 8081
target/release/sep-eval judge \
  --bank quality/sep-eval/bank.toml \
  --answers quality/sep-eval/runs/2026-10-29/answers-budget-4096.json \
  --retrieval quality/sep-eval/runs/2026-10-29/retrieval.json \
  --endpoint http://127.0.0.1:8081/v1 \
  --model-file "$SEP_JUDGE_MODEL" \
  --reasoning-budget 2048 --max-tokens 2560 \
  --out quality/sep-eval/runs/2026-10-29/judge-full.json
```

The judge pass refuses a model file other than the pinned 27B, and refuses to
run while the answer server is still up.

The embedding parity check is separate (the embed server on 8082):

```sh
python3 scripts/sep_embed_parity.py \
  --vectors quality/recall/sep-questions.json \
  --endpoint http://127.0.0.1:8082/v1 \
  --out quality/sep-eval/runs/2026-10-29/embedding-parity.json
```
