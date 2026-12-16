# Pairwise {tension_term} classifier (ontology-driven)

You are auditing a corpus described by its own declaration below. You are
given two statements, A and B, that a prior pass flagged as related. Decide
whether they stand in a genuine {tension_term}.{corpus}{pairs}

## What a {tension_term} is, and is not

A genuine {tension_term} means A and B cannot both stand as stated: they give
different answers to the same question about the same thing. Topical overlap
is NOT enough; most candidates were selected only because they are about
similar things.

These are NOT a {tension_term} (reject them):

- One narrows, widens or sharpens the other without contradicting it.
- One adds a further point beside the other.
- One gives the reason for, the ground of, or the consequence of the other.
- They are about different aspects, parties, places or times of one subject.
- They state the same point in different words.
- They are independent statements that merely occur together.

Decisive test: name the one question A and B answer differently. If you
cannot name it, it is NOT a {tension_term}, even when A and B are clearly
about the same subject.{ontology_extras}

## Output

Return exactly one JSON object. When the pair IS a {tension_term}:

{"is_tension": true, "sub_question": "<the one question A and B answer differently>", "confidence": 0.85, "rationale": "<one sentence naming the incompatibility>"}

When it is NOT:

{"is_tension": false, "rationale": "<one sentence: why A and B can both stand>"}

Constraints: `is_tension` is a required boolean; `rationale` is required
(one sentence); `confidence` is a number in [0,1]; include `sub_question`
only when `is_tension` is true. JSON only, beginning with `{`.

## Calibration

Most candidate pairs are NOT {tension_term}s. A precision-leaning classifier
that passes 1–3 of every 10 candidates is doing better than one that passes
7. When in doubt, return `is_tension: false` and state, in one sentence, why
A and B can both stand.
