# ONTOLOGY_METHOD amendments

The method is commonwealth-ai's `svrn/docs/specs/ONTOLOGY_METHOD.md`, read in
this checkout under the untracked `upstream/` copy and never edited here
(commonwealth-ai's copies of the ported slice are frozen; `docs/oicp-v0.7.md`
is the same arrangement for the wire). An amendment that corpus-engine-core
makes to it lives in this file, under the section it amends, newest first.
Where the two disagree, this file is the method for this repository.

## §Identity

### A surname's bearer, first initials, and diacritics (2026-12-19, operator: "fix what we can")

Three changes to the `person` name fold and blocking, from the review of the
whole-SEP build (19,430 people, 181,629 claims):

- **A surname's bearer.** A surname one given initial carries in at least
  90% of its several-word mentions (`names::DOMINANT_SHARE`) is a key of
  that initial's bearer, though others carry it too. Before, any second
  initial anywhere made a surname no key: Kant's parents ("Johann Georg
  Kant", "Anna Regina Kant") left all 985 bare "Kant" mentions to the
  model, which opened a second Kant record, and every later mention it put
  with both was refused as a contradiction. Such refusals left 6,579
  statements and 13,528 claims with no subject: Kant 834, Descartes 490,
  Russell 409, Leibniz 331. Only the bearer's full names carry the surname
  key, so "Anna Kant" never joins Immanuel by the surname. "Lewis", 233
  "David" in 304, stays the model's question.
- **First initials.** A named statement is shown no record of its surname
  whose names write it only with another first initial. The David Lewis
  record took H. D., Peter and Stephanie Lewis by model joins, then every
  later mention of theirs by key. The cost: one person written with two
  first initials ("H. Paul Grice", "Paul Grice") opens two records.
- **Diacritics and hyphens.** Names fold diacritics ("al-Fārābī",
  "al-Farabi"), and a hyphened word with a capitalised part ("al-Farabi")
  is a capitalised word, so it has a surname.

### Records are shown by name, every type; a person's one name is a key (2026-12-18, operator decision)

The method's proposers "bound which open records the model is shown" by
declared structure and by retrieval: the records nearest each statement in
meaning, and those of similar documents. For **every type** whose readers
name its particulars, a named statement is now shown only the records whose
names share a rare word with one of its own names (`resolve_records/blocks.rs`),
with what declared structure offers (a field naming the record, the
document's thread). Retrieval by meaning is kept for a type whose statements
are mostly unnamed; a mostly named type builds no nearest proposer, and its
few unnamed statements are shown the records of similar documents and of
declared structure. Ranking by meaning embeds every statement and record of
the type: on the full SEP read, a few unnamed among 154,577 person statements
set about two hours of embedding before the first RESOLVE call.

- A word is rare when few distinct names of the type carry it
  (`blocks::COMMON_WORD`), counted over every statement of the type before any
  document is resolved. Common words (given names, "university", "inc") drop
  out by count, with no list of them; a name whose every word is common keeps
  its rarest. A several-word name also carries its acronym. Diacritics fold.
- A statement no record shares a word with opens a record with **no model
  call**: no record can be it. Statements of one document with the same name
  open one record; names that differ but share a word ("Apple", "Apple Music")
  are the model's question.
- For the base kind `person`, a record is shown only when it shares the
  statement's surname (or, for "X of Y", the name before "of"): a shared given
  name is no compatibility.
- Blocking decides which records are shown, never a join; a join is still a
  key's or the model's. A document's window shows every block of its
  statements, so the model's partition may group a statement with a record
  shown for another; that join is refused and the statement opens a record
  (statements refused together that share a name open one). On the full SEP
  read before this rule, the David Lewis record took the names Hume, Smith
  and Lombard, and 242 records held another person's own name under another
  surname.

For the base kind `person`, the 2026-12-17 guard below gains one key: a
one-word name the corpus holds as no surname and as no given name is a
person's one name ("Aristotle", "Mencius") and joins by name
(`NameIndex::is_one_name`). A word that begins some several-word name ("Ivan",
"John") stays the model's question. The cost: a corpus whose people go by one
nickname never written with a surname joins them by that nickname.

Why: on 20 held-out SEP entries (the 1214 read, 1,052 person statements,
2026-12-18), a document was shown 65 to 96 records, mostly people written
about in similar terms. A call holds `CARD_WINDOW` cards and records together,
so most calls could ask about one statement. RESOLVE asked 380 calls and
merged distinct people: Broome with Parfit, Feldman and Skorupski; Strawson
with Grice, Putnam, Snowdon and Cassam; Aquinas with Keys; Socrates with Leo
Strauss. Shown records by name it asked 23 calls (the run 196 s against
589 s), kept those people apart, and joined two people the model had split
(Schölkopf, Foot). Every surname it leaves on two records is two people
(Benjamin and James Franklin, Gilbert and Peter of Poitiers) or a joint
citation. The one wrong join seen in review ("Martin" in the Strawson entry
shown Martin Heidegger, filed under his given name) is what the surname rule
for `person` closes.

**Narrowed 2026-12-20** (found by the layer contract tests, not yet the
operator's word): "every type whose readers name its particulars" is now
measured, not assumed. A type other than the base kind `person` is blocked
only when at least half its named statements share a rare word with a
statement of another document (`BlockIndex::names_meet`, `blocks::NAMES_MEET`):
its names are names, written alike wherever its particulars recur. Below that
its "names" are a reader's descriptions, and its records are offered by meaning
as before blocking. In the mail fixture an order was named "The board approved
it", "the six oak chairs" and "I am sorry to" in its messages; blocked, every
message opened an order of its own and no RESOLVE question was ever asked. The
base kind `person` is always blocked; the SEP build, which resolves only
`person`, is unchanged.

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
