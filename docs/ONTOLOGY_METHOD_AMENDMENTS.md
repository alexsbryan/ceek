# ONTOLOGY_METHOD amendments

The method is commonwealth-ai's `svrn/docs/specs/ONTOLOGY_METHOD.md`, read in
this checkout under the untracked `upstream/` copy and never edited here
(commonwealth-ai's copies of the ported slice are frozen; `docs/oicp-v0.7.md`
is the same arrangement for the wire). An amendment that corpus-engine-core
makes to it lives in this file, under the section it amends, newest first.
Where the two disagree, this file is the method for this repository.

## §Identity

### RESOLVE's model question is a card partition; `person` folds names first (2026-11-01, operator decision)

Two statements of §Identity are amended:

- "Every model question is a small closed one, answered in one forward pass
  as a distribution over single-token labels". RESOLVE's model question is
  now **one card partition per document and type**. Each statement no key,
  field or floor settled is a numbered card: the names its readers gave it
  and up to four of its document's lines. Each record the proposer offered is
  a card marked as an existing record, quoting other documents only as marked
  quotes (C2). A record that no asked statement may join is not a card (a
  supplied necessary value differs, or it is wholly other particulars of the
  statement's window); the forced choice never offered one either. The model answers groups of card numbers, at most
  `CARD_WINDOW` cards a call. Code judges the answer:
  - a card in no group is unanswered, in two groups duplicated;
  - a group with one record's card joins that record;
  - a group with two records' cards is a contradiction, never a merge;
  - a group with none opens one record;
  - every join still passes the necessary-value vetoes.

  Statements in different windows meet only through a record's card. The
  forced choice (`Answerer::Select`, `Answerer::Reason`) is kept and tested;
  it is no longer the build's answerer.
- Other names are carried "for RESOLVE to show and never compare". For the
  **base kind `person`**, the one the method declares when a reference names
  it and a recipe does not, RESOLVE now compares them **within one document**,
  before the card partition. Statements whose folded names meet are one
  card. The fold drops case, punctuation, a leading article and whitespace.
  A bare surname joins a full name with that surname unless two different
  given initials share it in the document. Names are never compared across
  documents, nor for any other type, nor for a recipe's own `person` type.
  Each such join is traced as its own decision (`folded`).

Why: `quality/ontology-value/spike8/PROTOTYPES.md`. On two SEP articles
against hand gold, the forced choice with reasoning asked 222-400 calls and
1.8-3.4M tokens per article, at statement-pair F1 .61 and .60. The card
partition used 5 calls and 13-18k tokens, at .78-.83 and .67. The name fold
scored 1.000 on persons on both articles and added little elsewhere, so it is
adopted for `person` alone.
