# Checking an answer against a package: the spec

For someone writing their own checker, with nothing but this page, an answer record and a published package.
It describes what `ceek-enrich verify` does (`crates/ceek-enrich/src/answer.rs`). A checker built from this
page must give every sentence the same set of faults. This is promise 14's first rung (`EVIDENCE_BARS.md`
section 8).

## What you are given

**An answer record**, a JSON file:

```json
{ "format": "cec-answer/1", "corpus": "<corpus id>", "question": "...", "query": {...} | null,
  "rows": [...] | null, "snapshot": { "atoms_sha256": "<hex>", "source": "<hex>" },
  "sentences": [ { "text": "...", "citations": [ { "token": "...", "revision": "..." | null,
                   "span": [start, end] | null } ] } ] }
```

Only `format`, `sentences[].text` and `sentences[].citations` are used for checking. A record whose `format` is
not `cec-answer/1` is refused.

**A package**, a directory written by `ceek-enrich publish`. Every file below is Parquet unless named otherwise. A package's Parquet files are compressed with zstd or snappy (both occur; a checker reads both, and should read any codec the Parquet format defines).

| Path | What |
|---|---|
| `cec-manifest.json` | JSON. `corpus_id`, and `atlas.atoms_sha256`: the digest of the records store the corpus served when it was published |
| `documents/part-*.parquet` | the current documents: columns `doc_id`, `text_sha256` (hex SHA-256 of `text`), `text` (`OPEN_LAYERS.md` section 2) |
| `revisions/documents/part-*.parquet` | documents an update replaced, same columns |
| `ontology/atlas/part-*.parquet` | the current claims: one row per record, columns `record_type` (`atom`, `edge`) and `payload` (JSON) (`ONTOLOGY_LAYERS.md`) |
| `revisions/snapshots/<snapshot>/<archive>/ontology/atlas/part-*.parquet` | an archived family, same columns; `<archive>` is its id |
| `tables/<table>` | a table the current table relations are pinned to, byte for byte (section "Table relations") |

A row whose `record_type` is `atom` and whose payload has `"atom_type": "Claim"` is a claim. Its fields are
under `payload.data`: `id` (for example `claim-0017`), `quotable_excerpt` (the quote), and
`attributes.__document_read_pin`, the pin: `document`, `text_sha256`, `revision` (may be absent), and `start`
and `end` when the quote was placed in the text. A pin with no `start` and `end` has a `range` reason
instead, or `receipts` (section "Derived claims").

**A claim id names one claim** in `ontology/atlas`, and one in each archive. A package in which a family holds an
id twice is not one family, and the check refuses it with no verdict: it does not choose a row.

## Table relations

A row of `ontology/atlas` whose `payload` has `"atom_type": "Relation"` and whose pin
(`attributes.__document_read_pin`) names a `table` is a **table relation**: one row of a table the package
carries as `tables/<table>` (a CSV with a header row, or JSON lines). Its pin holds `table`, `table_sha256`
(hex SHA-256 of the table's bytes), `row` (counted from 1, the header not counted) and `row_sha256`. A row's
digest is the hex SHA-256 of the row as one JSON object: its columns as keys in sorted order, each value a
string, a column with an empty value left out, no whitespace between tokens, UTF-8 with only `"`, `\` and
control characters escaped as JSON requires: `\b`, `\f`, `\n`, `\r` and `\t` in their short forms, any other control character as `\u00xx` with lowercase hex; `/` and characters beyond ASCII are not escaped (what serde_json writes).

How a table's rows are read, before any digest. The format is the file name's extension. A `.csv` table is
RFC 4180: fields separated by `,`, a field may be quoted with `"` and a `"` inside it doubled; a record ends at
`\n`, `\r\n` or a lone `\r`; the first record is the header; every record has as many fields as the header, or the table cannot
be read; no field is trimmed. A `.jsonl` table is one JSON object per line; a blank line (only whitespace) is
skipped and not counted as a row; a value that is a string is taken as it is, a `null` is left out like an empty
value, and any other value (a number, a boolean, an array, an object) is taken as its compact JSON text. Rows are
numbered in the order they are read.
Everything said below of a claim is said of a table relation too, except where this section says otherwise.
A package with no table relation has no `tables/`, and a checker for it needs nothing here. (The operator's
act of 2026-11-28.)

## Derived claims

A claim whose pin holds `receipts` is a **derived claim**: a statement no document makes (a bench's side,
`spec/ONTOLOGY.md` 4.3), whose pin is its receipt set, the ids of the claims it rests on (ledger row 50 (2a)).
It has no `start`, `end` or `range` of its own. Each receipt is opened in its place: it must name a claim of the
same family as the cited claim (the current `ontology/atlas` for an `atlas` token, that archive for an `archive`
token) whose pin has a `start` and `end` and no `receipts` and no `table` of its own. For a derived claim, faults
4 and 5 are judged on its receipts:

- **`cannot be reopened`** when `receipts` is not a non-empty list of ids, or for any receipt that names no claim
  of the family, has no `start` and `end`, holds `receipts` or a `table` itself, or whose `text_sha256` no text
  in the package has;
- **`wrong span`** for any receipt whose span `[start, end)` of its text does not match its own quote, and
  whenever the citation states a `span` (the derived claim has none).

Fault 6 is as for a claim, against the derived claim's own pin. Report each receipt beside the derived claim with
its own fault, so the premise that failed is named.

## Texts and spans

A text is addressed by its `text_sha256`, from the current documents or the revisions; both are searched. A
span `[start, end)` counts **Unicode code points**, not bytes, from the start of the text. To **fold** a string,
split it on Unicode whitespace and join the pieces with one space. Two strings match when their folds are equal.

## Citations

A token is five fields joined by `:`: `cite`, the corpus id, `atlas`, `archive` or `text`, a digest, and a claim id,
a table relation's id (`relation-…`) or, for `text`, a span.

- `cite:<corpus>:atlas:<atoms_sha256>:<claim>` cites a current claim. It is **issued** when `<corpus>` is the
  manifest's `corpus_id`, `<atoms_sha256>` is the manifest's `atlas.atoms_sha256`, and `<claim>` is a claim in
  `ontology/atlas`.
- `cite:<corpus>:archive:<archive>:<claim>` cites an archived claim. It is **issued** when `<corpus>` is the
  manifest's `corpus_id`, `<archive>` is an archive directory's name, and `<claim>` is a claim in that archive.

- `cite:<corpus>:text:<text_sha256>:<start>-<end>` cites a passage of a document's text (see "Passages"). It is
  **issued** when `<corpus>` is the package's corpus id, `<text_sha256>` is 16 to 64 hex digits and `<start>` <
  `<end>`. A digest shorter than 64 names the one text whose sha256 starts with it; a prefix two texts share, like
  a digest no text has, is `cannot be reopened`.

A citation may also state a `revision` and a `span`.

## The faults

For each sentence, collect the faults below. A sentence's faults form a set: each word counts once. The
words are exactly these:

1. **`uncited`**: the sentence has no citations.

For each citation:

2. **`token never issued`**: the token does not have five fields as above, or it is not issued. Nothing else
   is checked for that citation.
3. **`cites an archived revision`**: the token is an `archive` token, and it is issued.
4. **`cannot be reopened`**: the claim's pin has no `start` and `end`, or no text in the package has the pin's
   `text_sha256`.
5. **`wrong span`**: the text's span `[start, end)` does not match the claim's quote; or the citation states a
   `span` that is not the pin's `[start, end]`.
6. **`wrong revision`**: the citation states a `revision` that is not the pin's `revision`, including when the
   pin has none.

For the sentence as a whole (an operator Addition, 2026-12-17):

7. **`wrong holder`**: the sentence names none of the holders of the issued claims it cites, and names another
   record of a holder's type. A claim's holder is the record its `subject` names; claims without one, relations
   and passages are not counted. A record's names are its `canonical_name`, its `aliases`, and, when the
   canonical name is several words whose last is capitalised and three or more letters long, that last word
   alone. A name stands in the sentence when it occurs with case as written and no letter or digit on either
   side. "Dennett argued that a program cannot understand", citing a claim held by John Searle, names a person
   (Daniel Dennett) and not the holder: `wrong holder`. "Dennett replied to Searle's claim that …" names the
   holder and is not judged further; nor is a sentence that names no record of a holder's type. Report the
   records named and the holders cited, by canonical name.

For a table relation, faults 4 and 5 are judged on its row, not a text. Open `tables/<table>`: when its bytes
hash to `table_sha256`, the row is the one numbered `row`, and `wrong span` when that row's digest is not
`row_sha256`; otherwise the row is any row whose digest is `row_sha256` (a table that gained rows since the
relation was read). `cannot be reopened` when the package has no such table or no such row. A citation of a
table relation that states a `span` must state `[row, row]` (the pin's `row` twice), or it is `wrong span`. Fault 6 is as for a claim.

A check needs only what it names. Fault 5's first half is judged only when the span opens. Its second half is
judged only when the pin has a `start` and `end`: a stated span against a pin with none is fault 4 alone. Fault
6 is judged whenever a revision is stated.

## Passages

A `text` token names no claim: the words it holds are what its sentence quotes. Open the text by its
`text_sha256` (current documents or revisions) and take `[start, end)`. Then:

- **`cannot be reopened`**: no text in the package has that `text_sha256`, or the text is shorter than `end`.
- **`wrong span`**: a phrase the sentence puts in double quotes (straight or curly) is in none of the passages
  the sentence cites (a sentence citing two passages may quote each once), compared
  after folding, straightening curly quotes and apostrophes, and lower-casing; a phrase cut by an ellipsis
  (`...` or `…`) holds when its pieces stand in the span in order. Also when the citation states a `span` that
  is not the token's own `[start, end]`.
- **`wrong revision`**: the citation states a revision. A passage is pinned by its text's sha256 and has none.

A sentence that quotes nothing is shown beside the span and judged no further. A full stop inside a
double-quoted passage does not end the sentence, unless the quote mark is left open for more than 600 characters
(a stray mark).

## What you report

For each sentence: its text, its set of faults, and for each issued citation the opened span beside the
claim's quote. The answer passes when no sentence has a fault. `ceek-enrich verify` exits 0 then, and 3 when
any fault is found.

## What is not judged

Whether a sentence follows from the span it cites. Show the two side by side and judge nothing beyond fault
7, which reads only the names a sentence gives, never what it says of them.

Currency is not judged either. A current token whose document has since changed is not a fault here; that is
`ceek-enrich invalidated`'s question.
