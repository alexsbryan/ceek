# ONTOLOGY_METHOD amendments

The method is commonwealth-ai's `svrn/docs/specs/ONTOLOGY_METHOD.md`, read in
this checkout under the untracked `upstream/` copy and never edited here
(commonwealth-ai's copies of the ported slice are frozen; `docs/oicp-v0.7.md`
is the same arrangement for the wire). An amendment that corpus-engine-core
makes to it lives in this file, under the section it amends, newest first.
Where the two disagree, this file is the method for this repository.

## §Identity

### `person` folds names across documents, under a corpus-wide guard (2026-12-17, operator decision)

The 2026-11-01 amendment below compares names "within one document" and
"never across documents". For the **base kind `person`**, names are now also
compared across documents, as sufficient keys (`resolve_records/names.rs`):

- each name the readers gave a statement that has a capitalised word, folded
  as the within-document fold folds it, is a key (`__name`);
- its surname (`cards::surname_parts`) is a key too (`__surname`), unless two
  different given initials share that surname **anywhere in the corpus**. The
  guard is built over every statement of the type before any document is
  resolved, so a document early in the clock cannot join a surname a later one
  makes ambiguous;
- a bare name that is such an ambiguous surname ("Nagel", with Thomas and
  Ernest Nagel both in the corpus) has no key: it is the card partition's
  question, as before;
- a one-word name is a key only when the corpus holds it as the surname of a
  several-word name with one given initial ("Chalmers" beside "David
  Chalmers"). A one-word name never seen as a surname is most often a given
  name ("Ivan", "John"), and two documents' "John" may be two people: it is
  the card partition's question. Replayed on The Brothers Karamazov, book 1,
  every join the keys make is one the model also made; without this condition
  bare "Ivan" and "Grigory" would join across documents by name alone.

A statement whose keys name one record joins it with no model call (decided
`key`, traced with its key); keys naming two records are a contradiction,
never a merge. Every other type, and a recipe's own `person`, is unchanged.

Why: on 30 SEP entries read by DeepSeek-V4.1-Flash (`tutorial/sep`),
RESOLVE asked 1,309 `person` calls, about 90% of the run's spend, and its
graph still split Chalmers over 6 records and Davidson over 6, and joined
people cited together (Armstrong with Lycan, Block with Harman, Hobbes with
Gassendi). Replayed offline over the same reads, these keys settled 591 of
607 mapped person statements with no model, and the only clusters holding
two different full names were one person's variants ("Conwy Lloyd Morgan" /
"Lloyd Morgan", "Donald Davidson" / "Davidson Donald"). commonwealth-ai's
Phase 3a merged entities by the same kind of name evidence, with no model.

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
  documents (for the base kind, superseded 2026-12-17 above), nor for any
  other type, nor for a recipe's own `person` type.
  Each such join is traced as its own decision (`folded`).

Why: `quality/ontology-value/spike8/PROTOTYPES.md`. On two SEP articles
against hand gold, the forced choice with reasoning asked 222-400 calls and
1.8-3.4M tokens per article, at statement-pair F1 .61 and .60. The card
partition used 5 calls and 13-18k tokens, at .78-.83 and .67. The name fold
scored 1.000 on persons on both articles and added little elsewhere, so it is
adopted for `person` alone.
