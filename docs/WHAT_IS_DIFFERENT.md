# What this is, and what is different

ceek builds a local corpus from your own sources, searches it,
checks quotations against it, and runs research that returns a report with
its claims judged. It is a port in progress; the rough parts are named in
[ROUGH_EDGES.md](ROUGH_EDGES.md).

If you have built a simple RAG stack, the shape is familiar:

```
load files -> split into chunks -> embed -> vector index -> top-k -> prompt
```

This one keeps that shape and changes what is kept and what is checked.

## 1. The index is a cache. The layers are the corpus.

In a simple stack the vector index is the only copy of the work: the chunks
and vectors live inside the vector database. Here the corpus is written as
open layers first:

```
documents/   each document's text
chunks/      each chunk's text, place and hashes
embeddings/  one vector per distinct embedded text
```

The index is built from those layers and can be deleted and rebuilt
(`ceek rebuild`). A published corpus carries the layers, so installing
it elsewhere does not re-embed the text. An old index can be exported back to
the layers (`ceek export-layers`).

The point is not that the index is fast or clever. It is that the expensive
part — the embeddings, and later the ontology — is a file you can keep,
inspect, publish and reuse, and the index is replaceable. More:
[OPEN_LAYERS.md](OPEN_LAYERS.md). The round-trip is measured in
[PROOFS.md](PROOFS.md).

## 2. A quotation is checked, not just retrieved.

Retrieval gives you a passage near the question. It does not tell you whether
a sentence you wrote is in the source, or how it differs. The service has two
routes for that:

- `POST /oicp/v1/align` returns where a quotation stands in the stored texts
  and every difference between the two, in code points.
- `POST /oicp/v1/verify` judges a passage's claims against the same stored
  texts.

The stored text is kept by digest (`GET /oicp/v1/text/{sha256}`), so a
citation resolves to the exact bytes. More: [SERVICE.md](SERVICE.md). The
quote bench is in [PROOFS.md](PROOFS.md).

## 3. The ontology is an open layer too.

Enrichment is optional. It reads a corpus against an ontology and writes
typed records: entities, claims, questions, relations, edges. Those records
are not a hidden table beside the index. They are a Parquet family with a
key: the ontology version, the pass and its version, the config hash, the
model, and the evidence fingerprint. Every record also carries the hash of
the evidence it saw.

An install reuses the family when the key matches, and a changed chunk
re-evaluates only its own records. A different pass or model names the
rebuild instead of silently substituting. More:
[ONTOLOGY_LAYERS.md](ONTOLOGY_LAYERS.md).

Whether the highlights improve answers is measured, not assumed: the SEP
ablation in [PROOFS.md](PROOFS.md) does not show a clear gain on this bank
(judge +0.0119, strict −0.0289; both intervals include zero, with a budget
confound). The closed-book arm is the pre-training floor, and it is at least
as high as the grounded arms (strict 0.8357 vs 0.7671 atlas; judge 0.9388 vs
0.9312). A weaker writer (the 4B) shows the retrieval's value (judge +0.0315
over closed-book) but still no positive atlas marginal (judge −0.0117 vs
chunks-only). An "obscure" bank of specialist summaries makes it starker:
closed-book 54/60, chunks-only 44/60, atlas 46/60 — the retrieval and the
grounded prompt hurt the strong writer. A hybrid prompt (passages where
they help, own knowledge otherwise) recovers much of it (50/60), but the
closed-book still wins and the atlas adds nothing over chunks. The bank,
the prompt and the chunks' coverage are the limits, so this is not a
verdict on ontology in general.

## 4. Research judges every claim, and names what it could not find.

`ceek dr deep-research` gathers evidence within a budget, drafts a report, and
passes every claim through a local judge. Each claim gets one of four
verdicts: passed, failed, could not judge, or never ran. A failed claim stays
in the report, flagged. A source that did not answer, or a budget that ran
out, is stated in the report.

The judge is local. A frontier model can write better prose; it cannot make a
claim pass. A web leg is denied unless you grant consent. More:
[DEEP_RESEARCH.md](DEEP_RESEARCH.md), [NORTH_STAR.md](../NORTH_STAR.md).

## 5. It is local, and it is two systems.

No accounts, no hosted backend. You bring an OpenAI-compatible model server
(llama.cpp's `llama-server`, LM Studio, vLLM). The corpus engine and Deep
Research are separate crates: the corpus engine can run without the research
loop, and the research loop can run without the corpus engine's enrichment.
Neither depends on the other; they share library crates (the index, the
model client, the quote aligner), and the release binary `ceek` carries
both. More: [TWO_SYSTEMS.md](TWO_SYSTEMS.md), [PROTOCOL.md](PROTOCOL.md).

## What it does not do yet

- It has no chat window of its own. You ask from the command line or from a
  chat app you connect. The pages it serves in your browser show a record
  ([See your records](EXPLORE.md)); they do not take questions.
- Web crawling is refused in this build.
- Some extractors and chunkers from the original are cut; the supported list
  is in [RECIPES.md](RECIPES.md).
- The names are old in places (`SOVEREIGN_*`, `svrn`, `sovereign-*`).
- The HTTP service's install by id still asks the original project's recipe
  repository for the recipe, then installs the copy shipped in the binary.
  `ceek install <id>` does not ask; it uses the shipped copy.
- The port is in progress. The full list is [ROUGH_EDGES.md](ROUGH_EDGES.md).

## Where to start

1. [Try it](../README.md#try-it) installs a small corpus and searches it.
2. [RECIPES.md](RECIPES.md) makes one from your files.
3. [SERVICE.md](SERVICE.md) calls it from code.
4. [ENRICH.md](ENRICH.md) adds typed records.
5. [DEEP_RESEARCH.md](DEEP_RESEARCH.md) asks a question and gets a judged
   report.
