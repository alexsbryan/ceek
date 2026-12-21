# The UI layer: the same window onto every evidence graph

**Proposed on 2026-12-03; the operator opened the door the same day ("Do it").** Built so far: the door on
`ceek-enrich` with `corpora`, `grammar`, `ask`, `check` and `changed`, a citation token on every reopenable claim a
query returns, the receipt page, the engine's own query writer, the OpenAI-compatible face for turns, and a token
for a chat app that is not a process on this machine (§6), `research` through the door (§6), and kept questions,
run again after every update (§6, §7.3). Not built: the rest of the obligations in §7. A chat through Open WebUI
with a local model has answered, cited and checked (§6, "Tested").

## 1. The offering

The mission is to make machines' claims checkable by the people asked to trust them
(`svrn-docs/EVIDENCE_ENGINE_STRATEGY.md`): "One evidence graph, for any source. The answer is a view over the
graph. The model reads and writes; it is not the memory." For a person, the product "answers a question from what
you already have, says where the answer came from, and declines when it cannot" (`svrn-docs/FIVE_PROGRAMS.md` §1).

The person is anyone with a record they care about and a computer: a maintainer and their codebase, a lawyer and a
court record, a clerk and a city's minutes, anyone and their own archive. They can install a program and edit a
file. They do not write queries and they do not read offsets. They already have a chat app and a model, frontier
or local, and they keep using it.

## 2. What the person does

Four moves, the same for every record:

1. **Bring a record.** A recipe says where the record is and what kinds of things it holds. The engine reads all of
   it once, on their machine, into a graph in which every claim is pinned to its exact words.
2. **Ask, in what they already use.** The model turns the question into a query of the graph and turns the result
   into prose. The facts come from the graph, so an answer can be exhaustive ("every", "none", "how many"), can say
   "not in the record" and show what was searched, and comes out the same twice.
3. **Keep it.** The record changes. The engine knows which claims and which answers a change touches, and a
   question asked once stays answered.
4. **Hand it on.** Anyone can check an answer against the words it cites, with no network and without trusting the
   model, the engine's authors or the person who asked.

The promises in `docs/EVIDENCE_GOALS.md` are the evidence that these four hold. Their state is the scoreboard in
`docs/EVIDENCE_LEDGER.md`, not this page.

## 3. The layer

The UI is not a product of its own. It is one thin window, the same onto every graph, and nothing in it is
specific to a record. It has three parts.

**The recipe is the integration point.** Whatever a recipe declares (its kinds of things, the claims about them,
the relations between them, with their descriptions) is what can be asked, and it reaches the chat model as the
grammar of the graph. Bringing a new kind of record means writing a recipe, never changing the layer. A kind the
recipe does not declare cannot be asked about, and the engine says so rather than answering empty.

**One door, the same for every graph.** The two wires the program already chose (`FIVE_PROGRAMS.md` §1, §13.1):
MCP for tools and OpenAI-compatible HTTP for turns. Any host that speaks either reaches every graph the same way.
"Two faces, not an adapter per host": nothing is installed into the host.

**One receipt.** Every answer comes with the same view: the answer word, what it rests on (each claim's words,
document and version, opened from the record), what was searched and how much of it was read, whether it still
holds, and which sentences of the prose are the model's own. The view is the answer of record; the model's prose
is commentary on it. It is one self-contained page, shown inline where the host can (MCP Apps) and served by the
engine where it cannot.

## 4. What the door offers

A handful of capabilities, the same for every graph:

| Capability | What it gives the person |
|---|---|
| records | what they hold, how much of each has been read, and what custody each has |
| ask | the answer from the graph, with its receipt, or the engine's refusal in its own words |
| check | the model's prose filed as an answer: each sentence beside the words it cites, marked held or not |
| changed | what a change to the record touched, and for a kept question, the answer before and now |
| research | an open question worked through by the deep-research system, marked as a different grade of answer until its citations are pins |

`ask` takes the graph's query when the host's model can write one. When it cannot, the engine writes the query
with its own configured model, held to the grammar's schema, and counts that call.

## 5. The rules the layer keeps

- **The graph supplies the facts; the model translates and narrates.** The model never retypes rows or numbers.
- **Absence is an answer.** "Searched, not found" and "not searched" are shown as such, never as an empty result
  (rule 8).
- **What leaves the machine is said.** With a hosted model, the question and every result go to that vendor. The
  layer says so in words before the first answer, for any record whose custody is not public; unknown custody is
  not public. With a local model nothing leaves.
- **Model calls are counted apart.** The engine makes none to answer from the graph; the host's model makes the
  calls that write the query and the prose.
- **Handing on is a file.** The answer and the record's published package. No accounts, catalogue or hosted
  service (AGENTS rule 7).

## 6. How it is built

- **The door** is `ceek-enrich mcp` (`crates/ceek-enrich/src/mcp.rs`): Streamable HTTP on loopback
  (`--listen`, default `127.0.0.1:8790/mcp`) or stdio (`--stdio`); `--corpus` limits what it serves. Its tools are
  the binary's own verbs through the same functions the CLI prints from (`ontology_query::query_value`,
  `answer::record_value` and `verify_value`, `invalidated::invalidated`), so a door answer is the CLI's. `check`
  verifies against the corpus index itself, which `verify` already reads as a package.
- **The protocol** is upstream's dispatcher and HTTP framing, ported unchanged (`host-kit` `mcp`, `oicp-types`
  `jsonrpc` and `mcp`; `scripts/ports.py`). The receipt's resource methods sit in a handler around it, the seam
  upstream made for that.
- **The receipt** is one HTML file in the binary (`receipt.html`): the resource `ui://ceek-enrich/receipt` that
  `ask` and `check` name for an MCP Apps host. For a host that cannot show it (Open WebUI v0.12.5: its source has
  no MCP Apps support, no `resourceUri`, no `ui://`), every `ask` and `check` result over HTTP carries
  `receipt_url`, `/receipt/<id>`: the page with that whole answer in it, at a random id (128 bits). The receipt
  is the answer of record, so it is kept on disk, not in the door: one file per answer,
  `<data root>/receipts/<id>.json` (`crates/ceek-enrich/src/receipts.rs`), kept until the person deletes it, and a
  link opens after the door is restarted. The file is `cec-receipt/1`: the tool, the corpus, when, and the whole
  result before it was fitted to a reader. Not `cec-answer/1` itself, which is a written answer's sentences and
  their citations: an `ask` has no prose, and its answer word, coverage and notes have no place there; a `check`
  receipt carries its `cec-answer/1` record whole. A receipt that cannot be written is named in the answer's
  notes. The guard lets a `GET /receipt...` through without the token, because it arrives as a link clicked in
  the chat app (another site's navigation) and holds nothing without the id.
- **The map** (`crates/ceek-enrich/src/map.rs`, `map.html`; 2026-12-15): `GET /map` is a page of every document
  of every served record, placed by time and by conversation, and `GET /map.json` (`ceek-map/1`) is what it draws,
  made from the documents layers as they are. Nothing on it is a new setting: time is the recipe's `[gather] date`,
  conversations its `[gather] conversation` (one silent longer than `conversation_days` that resumes is drawn as a
  new one, as `expand_by` gathers it; a label keeps the case its titles carry), a quoted copy is counted and not
  drawn, the person is the first of `from`, `author`, `speaker`, `sender`, `creator`, `by` a record carries (the map
  names the field; names and addresses used together are one person, an address used under 5 or more names is a
  relay such as a tracker's noreply and joins no one, and "X via Y" is X), and a record
  whose conversations seldom overlap in time is drawn as events (meetings). `--notebook <file>` (repeatable)
  names the notebook files whose questions the map shows as matters: questions whose notes cite at least 4
  documents in common, at least a fifth of the smaller one's, are one matter, named by the conversation its
  notes cite that best joins being cited with sharing the questions' rare words (the runners-up are shown). The JSON's ETag is the records' and notebook's state, and the page asks for it every
  15 seconds, so documents an `update` adds land on an open map, marked, and the panel says how many joined
  conversations already there and how many started new ones; what arrived since the person last opened the map
  is told the same way (the browser keeps what it last saw). A document opens in the page through the door's own
  `read`. The map and its JSON stay behind the token: unlike a receipt, the JSON names every subject and sender.
- **The receipt in the chat itself.** A host that shows no page shows the person only what its model writes. So
  the text of an `ask` result is a short receipt, the same one a turn replies with (`turns::receipt_text`): the
  answer word and what it means, the query in words, each row with its quoted words, document, revision and
  token, what was searched, the notes, and the link, in Markdown, headed by a line asking the model to show it
  as it is. The two differ only in how the rest of the rows is reached (a person replies **more**; a model calls
  `ask` with `rows_from`). It is fitted to the result budget with the structured content (`fit.rs`).
- **The turn face** (`crates/ceek-enrich/src/turns.rs`): `GET /v1/models` lists each served graph as the model
  `ceek/<corpus>`, and `POST /v1/chat/completions` (streamed or not) runs the door's own `ask` on the turn's last
  user message, so the engine writes the query with its query model. The reply is the answer rendered as text (the
  word, each row with its words, document, revision and token, what was searched, and the query run); no model
  writes it, so the same question gets the same reply. A follow-up reaches the query writer with the last three
  earlier questions of the chat beside it; a reply that does not show every row says so and how many, and a turn
  that says only "more" runs the previous reply's query again from the next row (both read from the messages the
  app sends; the door keeps no conversation).
- **What a reader is handed is fitted to what it can hold** (`crates/ceek-enrich/src/fit.rs`). A result is measured
  as the reader receives it (an MCP result's text and structured content; a turn's reply) against a budget in
  tokens: the `ask` call's `budget`, else `--result-budget` (default 4000), else for a turn the request's
  `max_tokens`. Coverage detail gives way first, listed as far as it fits and the rest counted by judgement; then
  rows, the rest counted with the row the next page starts at (`rows_from`). The answer word and counts are never
  cut; a budget too small for one row still gets one, and is told. Seen before: one `ask` for 8 people carried 125
  coverage records (66 KB) and overflowed a 32k context. `grammar` sends its documentation once.
- **An answer that cannot be checked says so** in its own notes ("do not present it as checked"): when the record
  keeps no documents here, or when no row carries a token. `corpora` says per record whether answers can be
  checked (`checkable`), and `check` refuses in words when they cannot.
- **A record asked for by itself cites the passages about it.** A row nothing else cites (an entity the query
  lists, with no relation that carried it) cites the claims of a declared kind whose subject it is, each marked
  `mention: true` with its pin and token, so "the article discusses Hume" can be checked. They give way to the
  budget after coverage and before rows, the same number kept on every row and the rest counted on it
  (`mentions_not_listed`). A row that already cites something is unchanged.
- **Names are matched exactly, then by stated rules** (`typed_match.rs`, `Judge::resolve`). When no record of
  the type carries the folded name, the name is read as the one record every word of it is in, then the one
  within one edit (two from nine letters), and the answer's notes say so ("'Beonna' names no ruler atom
  exactly; it is read as 'Beonna of East Anglia' ..."). A rule several records meet substitutes nothing and
  names them. One exception, from principles (2026-12-07): when the words rule meets one record and the
  others it meets are joint records (a name joining two or more names with "and" or "&", the query's words in
  one part: "Karl Marx and Friedrich Engels" for "Marx"), the name is read as the one record. A question
  about Marx asks about the person; what the two said together is theirs jointly, not his alone. The joint
  record's statements are neither merged into his rows nor dropped: the door runs the query again with the
  joint record's name and lists its rows apart (`joint_records`, with their tokens and the query in words),
  and the notes say they do not count toward the answer (`typed_match.rs` `joint_record`,
  `ontology_query.rs` `joint_records`). Before it, "What positions do Marx and Engels take on private
  property?" named no record (communist-manifesto-doc).
  `--name-match exact` on the door and on `ontology query` turns the rules off. A role
  (`ruler role_of person`) is matched by the person who plays it: a role State on them, or a ref attribute
  declared `of` the role holding them.
- **A name no rule matches is read by meaning, and said** (`crates/ceek-enrich/src/meaning.rs`, door flags
  `--embed-model` with `--embed-base-url`, both or neither). Before the query runs, each name it asks for
  (not negated) that no record of its type carries, by name or by the rules above, is embedded beside every
  name of every record of that type; the nearest record is read for it when its cosine is at least 0.85 and
  at least 0.1 above the next record's. The answer says so three ways: a note with both cosines and the
  model ("read BY MEANING as 'taxation' ... looser than a name: the rows ... may be broader or narrower"),
  `read_by_meaning` in the result, and `asked_as` naming the question's word. A name not read is noted with
  why; a failed embedding call is named, never skipped. Measured on civil-disobedience-doc with
  qwen3-embedding-0.6b: 'paying taxes' to 'taxation' 0.889 (next 'money' 0.718), read; 'the government' to
  'the American government' 0.873 and 'American government' 0.814, too close, not read; 'religion' to
  'conscience' 0.739, not read. 'slavery in Mexico' reads as 'slavery' (0.854): a narrower name can read as a
  broader record, which is why the reading is never silent.
- **Two subjects through one statement's `subject` are asked each** (`ontology_query.rs`
  `one_subject_each`). A statement has one subject, so a query naming two records through one
  `<kind>.subject` matched nothing by its form; with every document read it came back `searched, not found`
  for "What positions do Marx and Engels take on private property?" while both men's positions are in the
  store (a wrong absence). Such a query is now asked once per named subject and the answers joined: every
  row of each, `stated` when any is, the shared word when they agree, else `not searched`; `asked_as` says
  "each of: ...", and a note says why.
- **A card group one window's reader contradicts is split** (RESOLVE, `resolve_records/cards.rs`
  `split_read_apart`). Each record a question names is only as good as RESOLVE's grouping of its
  statements. On brothers-karamazov-book-1-doc (2026-12-07) the reader was right (Ivan "son of" Fyodor
  Pavlovitch; Grigory "guardian of" Dmitri, read in their windows as their own particulars), but the card
  partition (Qwen4, one call for 41 cards) grouped Ivan's cards with Alexey's and Grigory's with Dmitri's,
  each pair on the same line of the novel. The gate refused the first window sibling and kept going, so
  Ivan's next-window statements joined Alexey's record and "Who are the sons of Fyodor Pavlovitch?" lost
  Ivan (8 statements refused as contradictions). A group holding two particulars one window read apart is
  now the model's error: none of its joins is trusted, and only the name fold, the keys and a name the
  readers gave both join its statements again. Replayed from the recorded answers (`resolve --asker
  recorded`, no model call): 16 character records where there were 11, 0 contradictions where there were
  8, Ivan, Grigory and the general's widow each their own record, the sons answer Ivan, Alyosha and Dmitri.
  It cost a merge where the readers' names never meet ("Alyosha's mother" left Sofya Ivanovna's
  record), until a split group was asked again (below). Of the seven other graphs replayed, two had
  such a group (communist-manifesto-doc, sep-consciousness-doc).
- **Duplicate records, named not fixed (civil-disobedience-doc, 2026-12-07).** "the State" and "the
  American government" are two records each because the card partition (one call, 20 `body` cards)
  answered them as separate groups; no code joins them, since the name fold that joins identical names
  within one document is the base kind `person`'s alone (A1b, the method as amended by the operator,
  2026-11-01). Extending the fold to every entity type is a change of that method, so it is the
  operator's. Even merged, "How does the text judge the government?" stays `not searched`: 'the
  government' is in 'American government', 'the American government' and Massachusetts's 'the State
  government', and meaning cannot choose (0.873 against 0.814).
- **Stray negations did not survive main.** Re-asked on 2026-12-07 with main's binary, none of the eight
  queries behind last night's `not searched` answers carried a negation (the `where` that can only be null
  above); Gipeswic and the conceivability argument came back `stated`. Three stay `not searched` for the
  pick of one listed value: the record says Gennaro and Van Gulick "propose" a higher-order theory, G. F.
  Stout "criticizes" epiphenomenalism and Jackson "argues for" the knowledge argument, and the questions
  ask "holds" and "rejects". That one stance implies another is the recipe's to declare, not the
  engine's to guess.
- **A listed value its own quote says the reverse of is refused** (`document_read/field_check.rs`, run by
  `resolve` before RESOLVE through the same asker). A check of the pinned graphs (2026-12-07) found four
  `stated` rows whose stance reversed their quote: Balog "argues for" the conceivability argument (her quote
  is its reductio), Chalmers "proposes" a problem for evolutionary theory ("evolution poses no special
  problem"), Chalmers "argues for" physicalism ("neodualists ... refute physicalism") and Milton "advocates"
  licensing ("one of your published Orders ... were called in"). The layer at fault is the window reader:
  each quote held the direction, and the value picked was the quote's speech act ("argues", "suggest",
  "tried to use", "affirm and hold by argument"), not its direction toward the record named beside it.
  RESOLVE and the query carried the reading faithfully. Now every statement with a listed value and a
  reference read (a stance toward a theory, a verdict on a body) is shown again, ten to a call, as the
  reader wrote it (its kind and field descriptions, the reference's other names) beside its quote, and the
  model answers `says`, `says the reverse` or `does not say` with the quote's words that decide it. A
  verdict whose words are not the quote's is no verdict; `says the reverse` makes the listed field
  `unknown`, its reason naming the value and the words, and the statement stays with its record.
  Run over the nine graphs (`resolve --asker recorded`, Qwen4): 1,066 such statements, 110 calls, 33
  refused (19 of them stances). Three of the four are refused (Balog; Chalmers and Foster on the
  neodualist quote; Milton); Chalmers on evolution is not: the check read "to suggest that there might be
  fundamental laws" as "proposes" and called it `says`. Read by hand against their quotes: of the 19
  stances refused, 15 were reversed readings and 4 true (two `explains` and one `predicts`, values with no
  reverse, and Paine "advocates" independence over "Ye that oppose independance now, ye know not what ye
  do"); of 45 kept stances drawn at random, 41 have the quote's direction and 4 are reversed and kept
  (Milton "opposes" Christian liberties, Webster "opposes" the Constitution, Marx and Engels "oppose" class
  struggle in a sentence about German socialism, Madison "opposes" the minority's security). So about one
  true stance in 150 is lost and about one reversed stance in five is caught: the check removes the
  reversals a quote states outright, not those that need the paragraph or the speaker. The 14 non-stance
  refusals (verdicts, relations, life events, citations) were not read one by one.
- **The check no longer shows the value it judges** (2026-12-08). After the re-resolve of 2026-12-07
  three reversed rows still stood: Marx and Engels "advocate" private property ("you reproach us with
  intending to do away with your property. Precisely so; that is just what we intend"), Balog "argues
  for" the conceivability argument, Chalmers "proposes" a problem for evolutionary theory. Each was
  asked, with its quote as the pin and the value in the statement; Qwen4 answered `says` for Marx and
  Engels ("that is just what we intend") and Chalmers ("One response ... is to suggest"), and `does not
  say` for Balog, whose conditional takes no side alone. The layer was the check's framing: shown the
  value, the model matched its verb to the quote's speech act, the window reader's own mistake; and
  Balog's direction is in her next sentence, a statement of its own. Batching was not it (the other
  items of the same calls were judged). Now one call per resolve reads each listed field's values as
  `for`, `against` or `neither` and who stands toward whom (subject toward record, or text toward
  subject); a value of no direction (`explains`, `predicts`, `defines`, `describes`, `example`, `rules`)
  has no reverse and is not asked. Each other statement is asked as a question without its value
  ("Where does Karl Marx stand on private property?"), the quote alone first, then, where it took no
  side, beside the same subject's other quotes on the same record in that section; the opposite of the
  value's direction refuses it. A first cut that asked "the direction of `stance: ?`" still answered
  `for` on "She further argues"; one that showed the neighbours at once refused "In Germany they fight
  with the bourgeoisie" (`allied with`) on the France sentence's words. Re-resolved with Qwen4 on copies
  (`ceek-enrich resolve <id> --asker recorded`, field_check answers dropped): communist-manifesto-doc
  141 statements, 76 not asked, 4 refused (Marx and Engels on property, Marx and Engels "advocate"
  inheritance over "Abolition of all right of inheritance"); sep-zombies-doc 40 statements, 2 refused
  (Balog, Chalmers on evolution). All six are reversed readings, read against their quotes. The
  model's answers move between runs: two earlier runs of the same design also refused Hawthorne and
  Braddon-Mitchell "argue for" the conditional analysis (they do) and Marx and Engels "advocate"
  education ("rescue education from the influence of the ruling class").
- **An unlinked statement naming the asked record is no absence** (`ontology_query.rs` `unread_mentions`).
  common-sense-doc's "What positions does Paine take on monarchy?" answered `searched, not found` while the
  reader had read 21 of Paine's positions with idea "monarchy": the name was on five `idea` records (two
  named "monarchy", three aliased so), so the reference derivation linked none (`derived_decisions.jsonl`,
  outcome `nothing`). A statement of the kind the query links through, its field read with a value naming
  the record the query names and linked to no record, now makes the answer `not searched`, naming them.
  On a copy of the pinned graph the question now answers `not searched`, naming the 21 statements.
- **Cards sharing a name are shown in one window** (RESOLVE, `cards.rs` `arrange`). The two "monarchy"
  records were never merged because the model never saw them together: the 75 `idea` cards were asked in
  document order as windows of 60 and 15, the two "monarchy" cards fell in different windows, and groups
  never cross windows. When a type's cards exceed one window, cards whose readers gave a name in common
  are now laid side by side and packed so no window cuts such a run that fits in one; the model still
  decides sameness. Re-resolved (two live card calls for `idea`): 51 idea records where there were 55, one
  "monarchy" holding "Kings", "government by kings", "monarchical governments", "regal authority" and
  "royalty", every position read "monarchy" linked to it, and the question `stated` (23 rows in the store).
- **A split card group is asked again** (`cards.rs` `ask_split`). The split above trusted none of the
  model's joins, so "Alyosha's mother", grouped by the model with Sofya Ivanovna and the general's widow
  (read apart from Sofya in one window), became her own record: no name of hers meets either. A split
  that leaves more than two parts is now asked once more, its parts as cards and the pairs read apart
  named; the answer joins the parts unless it puts a pair read apart together or leaves a part out, when
  the rebuild stands. Replayed on brothers-karamazov-book-1-doc (`resolve --asker recorded`, two new
  calls): 15 character records where there were 16, "Alyosha's mother" and "the crazy woman" on Sofya
  Ivanovna's record, Ivan, Grigory and the general's widow still their own.
- **Every answer says what was run** (`asked_as`): the query in plain words, made from its parts by fixed rules
  (`TypedQuery::in_words`), shown in the text, the turn reply and the receipt. A condition the writer dropped is
  missing from it and one it added is in it.
- **What the query does not express is named, and the answer is then `not searched`.** The grammar asks the
  writer (the engine's or a chat model) to list in `not_expressed` every part of the question the query does not
  express; the rows stay, as what matches the rest, but are never called stated, and no rows is never an absence.
- **`searched, not found` means the record was read for it and does not say it.** When to give it, from first
  principles (2026-12-06):
  - A record no document's fields name (one a reader found in the text) is searched in every document when the
    document reader read the corpus, since it looked for every declared kind in every window; each document
    counts as judged only where that reader judged it, and the answer names the read and its model
    (`ReadScope::everywhere`). With another reader such a record is searched nowhere. Counting only documents
    holding a claim about it would be circular: a document the reader missed it in would drop out.
  - A name no record carries stays `not searched`, even after a full read: it may be another name for a record
    (the hoard says Eoforwic, not York).
  - An empty answer that the query's own negated conditions or its pick of one value of a listed attribute
    emptied is `not searched`: run without them, the query finds rows, and the answer names them. A reader picks
    one value of a list per statement ("holds", "proposes", "argues for"), so one value says nothing of the others.
  - A recipe may declare a listed attribute `exclusive = true` (the operator's frame act, 2026-12-06): one value
    applies per record, as a coin has one metal. A pick of one of its values is then no such pick: a record stating
    another value is one the value is not, so "which coins are copper?" is `searched, not found` when no coin is
    copper and every coin asked of has a stated metal that reads. A coin no statement gives a metal keeps the
    answer `not searched`, and the notes name it (`typed_match.rs`, `Judge::unknowns`). A record stated with two
    values is a conflict in the source: the answer's notes and `ceek-enrich disagreements` list it, with the
    statements giving each value, and nothing chooses between them.
  - A value that does not read, or no value under a negated condition, keeps an answer from being an absence;
    no value under a condition that asks for one does not (EVIDENCE_BARS.md bar 4: a deleted stated fact answers
    `searched, not found`), except under a pick of an exclusive attribute's value, above. The notes name the records no statement gives the value for.
  - A reader may split one sentence into several statements of one kind about one record, each holding some of
    its fields (the install-proof read of the hoard: "A silver penny of Beonna, ... struck at the Gipeswic mint"
    as three `coin_fact`s, one each for the metal, the ruler and the mint). Statements of one kind about the same
    record pinned to overlapping words of one document are one statement of the source, so conditions on one
    statement read their fields joined, two values of a field both kept (`typed_match.rs`, `Joining::Pinned`).
    This is done when the query is matched, not by RESOLVE: the graph keeps what the reader recorded, every graph
    already built is read this way without a re-resolve, and a row cites each statement that held a field it used.
  - An empty answer the looser reading fills (each such condition read over every statement of its kind about the
    same record, wherever pinned: `Joining::Subject`) is `not searched`, naming the rows: the source may say it
    across two places, and the engine cannot tell.
  - A reader's mark that a statement's field "states no value" is not trusted for an absence when the
    statement's own pinned words name the record the query names through that field: the answer is `not
    searched`, naming the statements; nor when the reader gave that record as who says the statement (its
    `said_by`, resolved to the claim's `attributed_to`: federalist-10-51-doc, 2026-12-07, Madison's positions read
    with Madison as their voice and their `holder` marked unstated, answered `searched, not found`). Only ref
    fields are checked, a name being a thing to look for in the words;
    a free-text, time or quantity value has no such candidate, and finding one would be a second reading.
  - Measured on wessex-hoard-doc (31 open dev questions) and sep-consciousness-doc (10 probes), both read by the
    document reader with Qwen4-35B-A3B and asked through the door's query writer: 0 wrong `stated`, 0 wrong
    `searched, not found`, 3 true absences (`target/absence/`, not in git).
- **A kept question** (`crates/ceek-enrich/src/kept.rs`, 2026-12-06): `ask` with `keep: true`, or
  `ceek-enrich keep <corpus> --question <text> --query <json>`, stores the question, the typed query that was run
  (the host's, or the one the engine wrote, so a re-run needs no model) and the answer as given (answer word,
  each row with its cited words, document, revision, currency and token, the source snapshot), as
  `<data root>/kept/<corpus>/<id>.json` (`cec-kept/1`). The first user is one person on their own computer, so
  nothing runs in the background: every kept question of a record runs again as the last step of the verb that
  changed it (`update`, `reindex`, `refresh`) and of the verbs that read its graph again (`resolve`, `build`),
  and each run is recorded beside the one before: the answer word before and now, the rows added and removed,
  and the rows whose cited words or their currency changed. A citation's token alone is no change (every reading
  of the graph makes new ones). A run that cannot be made (a refresh drops the graph until `resolve`) is
  recorded as `could not be run`, never as an answer. "Changed since you last looked" is the latest run against
  the answer the person last saw; `corpora` counts them per record ("1 of your 2 saved answers changed") and in
  all, every `ask` over the record says so in its text receipt, and `changed` with only the corpus shows each,
  before and now. Seen is explicit: `changed` with `mark_seen: true` (the listed ones only), or
  `ceek-enrich kept seen`. A question asked of a past snapshot is not kept.
- **The graph after an update.** `update` and `reindex` re-read and re-embed the changed documents, rebuild the
  `[records]` tables and rewrite the read windows; `refresh` builds a new index and drops the old graph. On a
  record with a graph, each then reads the graph again the way it was last read, through the one function
  `install` uses (`full_install::after_documents_changed`, `read_into_graph`), and the kept questions run after
  it, so they answer from the new claims (`tests/kept.rs`):
  - read by the document reader: the read checkpoint is carried to the windows now, matched by their words
    (`read-windows.json` records what each window held when it was read; window ids are positions, so a
    changed document can move every window after it), and only a window whose words changed is read again;
    then `resolve --asker recorded` (the model answers only questions no earlier run answered) and the export.
    The reader comes from the same flags or models file as `install`;
  - resolved with `--no-reader` (its claims read by the recipe's rules): the same `resolve` again, no model.
    How a graph was last resolved is recorded by `resolve` and `install` (`install-state.json`), never guessed.

  When the graph cannot be read again (no reader given, or a record that does not say how its graph was
  resolved) the index is still updated and the verb says the graph is behind and names the command that brings
  it current (`ceek-enrich install <id>` with the reader, which reads only the windows not yet read). A kept
  question run then still answers from the claims read from the old documents; its cites' currency says `not
  the current source`, which counts as a change, and the run records `graph.read_again: false`, which `changed`
  reports ("the graph is behind the record") until the graph is read again.
- **A document in several parts.** The install stores a Markdown file as one document in several texts, one a
  heading-bounded section, numbered 0, 1, ... (`wessex-hoard-doc`, `federalist-10-51-doc`). `update` compares
  such a document part by part (`source_update`); when a part changed, or the parts are more or fewer, it stores
  the document again whole, every part under its ordinal, and writes its chunks to the chunks layer with their
  ordinals (`CorpusUpdater::apply_update_parts`), so the index is what an install of the edited file leaves
  (`update::from_source::tests`). What it costs is what changed: a chunk whose words the embeddings layer
  already holds takes its recorded vector, as in the install, so the model embeds only the edited chunks; and
  the windows whose words did not change keep their read, so the reader reads only the windows holding the
  edit. A name whose parts do not come one after another in the source is refused (the install would number
  them from 0 again). Not done: the delta does not cut a chunk past the embed model's limit as the install does.
- **Tested:** `crates/ceek-enrich/tests/kept.rs` builds the citations demo's record (a rule reads the server's
  timeout, no model), keeps "What is the server's connection timeout?" through the door, changes the line to
  `int timeout = 30;`, runs `update` (the kept answer: still stated, its cited words no longer the current
  source; the graph behind) and `resolve` (the 5-second claim gone, the 30-second claim added, at revision a2),
  and sees the count in `corpora`, the line in an `ask`'s text, before and now in `changed`, and nothing flagged
  after `mark_seen`. With the currency left out of the comparison it fails (the update's run showed no change).
- **Connecting a chat app** is `docs/CONNECT_A_CHAT_APP.md`.
- **The query writer** (`--query-model` with `--query-base-url`, both or neither): an `ask` with a `question` and
  no `query` has the engine write the query with upstream's planner call (`QUERY_SYSTEM`, the grammar's schema as
  the output constraint, T 0, one retry), on the chat client every model call of this binary uses, so a host off
  this machine is refused without `--query-consent`. The result names the query, the model and the calls. A query
  the model gets wrong is refused by the engine as any other (`query_invalid`); with no writer the door says so.
  The retry is shown the query it replaces and why it was not run: it did not parse, or its form says it matches
  nothing (a condition beside its exact negation at one level, the same filter or the same relation to the same
  name and `where`, refused on every path by `TypedQuery::negated_twin` in the typed check). Qwen4 padded queries
  so ("struck at London and not struck at London"), and a grammar instruction against it did not stop it; the
  engine never drops the twin itself, and a twin on the retry is run as written and refused, query shown. An
  attempt not run is in the result too (`written_by_engine.not_run`: its query and why). A negation is refused
  the same way when the question does not ask for it: each negated filter or relation, at any level, carries
  `asked_by`, the question's words that ask for the exclusion, and when the question is known (an `ask` with a
  `question`, a kept question's re-run) the engine finds them in it, case and punctuation folded, whole words
  (`TypedQuery::unasked_negation`), else `query_invalid` naming the condition. Why: an answer cites the source
  for each fact, and a narrowing by exclusion should cite the question; the writer added "not linked to any
  attribution" to "which coins were struck at Eoforwic?" and the answer came back `stated` without the
  Aldfrith sceatta. The check reads words, not meaning: a writer quoting question words that ask for no
  exclusion passes it. A query with negations and no question is run unchecked, and its notes say so.
  Why the writer wrote that negation (judged from what it saw): the schema cut a relation inside a `where` off
  after `asked_by`, with no `where` of its own, while the model closes every relation with `"where": ...`, as
  the examples do; unconstrained it wrote `"where": null` and stopped, constrained it lost its place and
  opened another top-level relation, "not linked to any attribution" on 8 of 8 "struck at <mint>" questions.
  Such a relation now has a `where` that can only be null, and 10 of 10 stopped. When the writer's retry still
  excludes what the question does not ask for, the engine runs the query without exactly those conditions
  (a citation that fails is marked and not trusted, as a quote that does not align is) and says so: in the
  notes, in `asked_as` ("dropped: ..., which the question does not ask for") and in
  `written_by_engine.dropped`, the written query kept in `not_run`. A twin is still refused; a host's own
  query is never edited.
  A statement written the wrong way round is retried with the store's word on it. A statement kind with a ref
  to its own subject's type (kinship: `subject` and `relative`, both characters) is two-party, and the schema
  admits the target on either side, so nothing in the form says which the question means. Read from what the
  writer saw (brothers-karamazov-book-1-doc, 2026-12-07; the prompt is the grammar's documentation, whose
  `tie` reads "what the subject is to the relative"): it chose `tie` for the target ("wife of" for "whom did
  Fyodor Pavlovitch marry?") and then put the named record on the `subject` side, "Fyodor Pavlovitch is wife
  of the one asked for"; once it asked for both readings at once ('wife of' him and he 'husband of' them,
  which the record must then state both); once it padded "sons of" with a name containing "son". Before a
  retry is left, a written query that matches nothing is read again by the store (`sides_reversed`): with one
  two-party statement's sides swapped (`TypedQuery::sides_swapped`), and with only one of two statements that
  read one tie both ways (`TypedQuery::both_ways`). When one of those matches, the retry is shown what the
  query asks in words, what the other reading would be, how many records it holds (named), the record's words
  for the first and that reading as a query, and the writer
  writes the query again or keeps it; the engine never swaps sides itself, the last attempt runs as written,
  and the query held back is in `not_run`. Only form and store are read: a question whose true answer is
  empty while the swapped reading is not costs one more call and may be swapped wrongly by the writer.
  Measured with Qwen4-35B-A3B through the door, each question 5 times, right direction / `stated` with the
  right rows: "Whom did Fyodor Pavlovitch marry?" 0/0 before (3de5c141: 4 backwards, 1 both ways), 2/2 with the
  reason in words only (3 retries wrote the same query again), 3/3 with the other reading's quote and query
  shown (the 2 misses named him on the kinship itself, which no side check sees); "Who was guardian of
  Dmitri?" 3/3 before, 5/5 and 5/5 after (2 by the retry in the first run); "Who were Dmitri's guardians?"
  5/5 throughout. Not this cause, and not fixed: "Who are the sons of Fyodor Pavlovitch?" was `stated` 3, 1
  and 0 of 5 across the three runs; every miss was a first call (whose prompt this does not change) that gave
  the target a `name` filter the question does not hold ("contains 'son'", "eq 'Fyodor Pavlovitch'"), and
  most came back `searched, not found`, a wrong absence. "Which people does Thoreau invoke as authorities?"
  (4/5, 5/5 `stated`) and "How does Milton judge the Inquisition?" (0/5, 0/5) go `not searched` when the
  writer names the essay's own author in `not_expressed` ("Thoreau invokes", "How", "Milton"); the
  `citation` and `judgement` kinds are the text's own act, so nothing is missing, and nothing here reads it.
  The 24 questions of cec-graphs' `answers-after-resolve-2026-12-07.jsonl`, asked once each after: 19 with the
  same answer word, the marriage, the guardian and Thoreau's authorities now `stated`, and two now `not
  searched` that were `stated`, each on a first call with no two-party statement in it (for which the store
  is not read and the path is the one before): Thoreau on "paying taxes" (an `idea` named 'paying taxes',
  matching none) and "Which writers does Milton cite as authorities?" (Milton named in `not_expressed`, as
  above). The three common-sense-doc questions had no earlier answer to compare.
  Every value condition cites the question, as every negation does (`TypedQuery::unasked_value`, the
  writer's path only): each filter's `asked_by` names words of the question; a name (`name`, `other_name`)
  is in the question (folded, whole words), is not put both on the target and on the record the target is
  joined to, and is never on a statement kind, which has no name. A query that fails is refused with the
  reason and retried. On the retry's failure the offending name is taken out (a `name` filter dropped, an
  `other_name` read as any) and said as a dropped negation is; an uncited filter on any other attribute
  runs as written, its refusal in `not_run`, since taking out "tie 'son of'" would answer every kin as the
  sons, a wrong `stated`. The grammar's `asked_by` sentence and its example filters say this (the eighth
  departure in `tests/typed_prompt.rs`).
  A listed value is asked for only by words that mean it (`meaning::value_asks`, `meaning::means`; a door
  with `--embed-model`). A filter picking one value of a listed attribute (`text, one of [...]`) whose
  cited words do not hold the value's own words is read by meaning: the cited words and every listed
  value are embedded in one frame built from the statement's declared parties ("a person who {} an idea"),
  and the words mean the value when no sibling is nearer by 0.03 or more and at most one sibling is within
  0.03 of it either way. One is allowed because an embedding does not carry a statement's direction:
  "marry" reads 'husband of' 0.844 and 'wife of' 0.827 (every other tie 0.739 or under), and which side
  is the side check's. A first version that required the value to be nearest by 0.03 refused "marry" for
  'wife of'; the writer then dropped the tie and "Whom did Fyodor Pavlovitch marry?" came back `stated`
  with all seven of his kin, a wrong answer (the 27 once, 2026-12-07). A filter
  that fails is refused with the cosines and retried; on the retry's failure it is dropped and named
  ("with stance 'advocates' (asked by "take", which does not mean it)"), and the rest runs, whose rows
  carry each value. A door with no embedder runs the filter and says it was not read by meaning
  (`not_run`). Why: "What positions does Paine take on monarchy?" was written with `stance 'advocates'`
  cited by "take". Measured with qwen3-embedding-0.6b in that frame: "take" is nearest 'predicts' (0.877),
  'defines' 0.875, 'advocates' 0.862, so it means none; "argues for" is 'advocates' by 0.086, "rejects"
  'opposes' by 0.089, "support" 'advocates' by 0.058; "positions" is 'advocates' by 0.005, refused. The
  bare words with no frame read worse ("argues for" nearest 'opposes'), and the attribute's declared
  description added to each value narrowed every margin ("support" 0.018), since one description is shared
  by all the values; no value has a description of its own. Exact words ("rejects" for 'rejects') are not
  embedded.
  Measured on 2026-12-07, 5 asks each before (65cf55ac) and after (the first version, nearest by 0.03),
  doors with the embedder: "What positions does Paine take on monarchy?" was written with stance
  'advocates' cited by "take" or "take on" on 2 of 5 asks before; after, 4 of 5 were refused once and
  rewritten without it, and none ran with it. The answer stayed `not searched` 5/5 both ways, for a
  reason the writer cannot reach: the common-sense-doc copy re-resolved with c6c4add9 (`resolve
  --asker recorded`, 50 new calls) still holds three `idea` records named "monarchy" (60 idea records,
  not the 51 c6c4add9 reports), so 21 positions read "monarchy" link to none (`unread_mentions`). The
  three SEP questions cite their value's own words ("rejects", "holds") and were `not searched` 5/5 both
  ways. The 27 once after, against round 2: Thoreau on "paying taxes" now `stated` (the name read by
  meaning), Paine on monarchy `not searched` (was `searched, not found`), and the marriage wrong as above;
  the rest the same answer word. The rule that allows one converse was watched by test and plant only:
  Qwen4 went down again before its asks ran.
  A question emptied only by the one listed value its query picks, while sibling values have rows, is
  already `not searched` and names those records (`emptied_by`): the three SEP questions' written queries
  run with no model (2026-12-07) answer `not searched` naming G. F. Stout ("Who rejects
  epiphenomenalism?"), Gennaro, Van Gulick and Kriegel ("Who holds a higher-order theory?") and Jackson
  ("Who rejects the knowledge argument?"); the values those records hold are not named.
  The record's own voice is read as expressed. A writer's `not_expressed` part naming the ontology's
  `voices.self` (declared now for civil-disobedience-doc, areopagitica-doc and common-sense-doc: Thoreau,
  Milton, Paine) is expressed when no statement of a kind the query reads has that voice as its subject, so
  those statements are the text's own act (a `citation`, a `judgement`); Thoreau's own `position`s have him
  as subject, so a position query must still name him (`ontology_query::own_voice_expressed`). A part that
  is only an interrogative ("How") is expressed too. Each is named in the answer's notes. Federalist 10/51
  (Madison and Hamilton) and the Manifesto (Marx and Engels) have two voices, which `self` cannot hold. A
  graph installed before its recipe declared `self` needs its ontology exported again; the measure below
  set it in a copy's `atlas/ontology.json`. Such a graph now says so: a standing part that names a record no
  statement the query reads has as its subject, under an ontology with no `self`, is named in the notes
  with why it is not read as expressed (`ontology_query::voice_undeclared`). cec-graphs' areopagitica-doc
  is one ("Which writers does Milton cite as authorities?" `not searched` 5 of 5 asks, 2026-12-07: the
  writer named "Milton cites", rightly, since a `citation` has no party for the one who cites).
  A value the question's own verb picks is refused. A listed value says how a statement's subject stands
  to its other party; when the question asks for the statements by their declared name ("What views
  ..."), names their subject as the verb's subject ("does Chalmers hold") and names none of their other
  parties, the verb has no object but the statements and picks no value (`meaning::question_verb_values`);
  refused and retried, repeated it is dropped and named. "Who holds a higher-order theory?" and "Who
  rejects epiphenomenalism?" give the verb a theory, so their value stands; "Which judgements condemn the
  Church?" names the body after the verb. "What views does Chalmers reject?" is not separated by this
  rule. "What views does Chalmers hold?" (sep-consciousness-doc) went from 4 of his views (stance
  'holds', 3 of 3 asks) to all 15, 5 of 5 asks, each refused once and rewritten.
  Measured, 5 asks each before (669cf1c5) and after: "Who are the sons of Fyodor Pavlovitch?" `stated` 5/5
  and 5/5 (the stray name did not recur in these 10 asks, so the test holds that fix, not this number);
  "Which writers does Milton cite as authorities?" 0/5 and 5/5; "How does Milton judge the Inquisition?"
  0/5 and 5/5. The 27 of cec-graphs' questions.tsv asked once after, against the run before: 24 the same
  answer word, 3 now `stated` (Milton's authorities, the Inquisition, "How does Paine judge Britain?"), none
  worse; one name refused on the way (Milton's authorities written with 'John Milton' as the cited person,
  corrected on the retry). Every `stated` row was read against its quote's meaning: the writer's queries
  ask what the questions ask, but the graphs hold four statements read backwards, a reader's error the
  writer cannot see: Madison "advocates" faction (he advocates controlling its effects), Marx and Engels
  "advocate" private property ("intending to do away with your property"), Milton "advocates" licensing
  (the Order "called in"), and Balog "argues for" the conceivability argument (her argument is a reductio
  of it).
  Tried on 2026-12-03 with a local Qwen2.5-0.5B: both of its queries were refused, visibly, and none was answered.
  With Qwen4-35B-A3B (2026-12-04) each of seven questions took one call and a valid query, among them a numeric
  filter ("weigh more than 1.2 g"); one was a poor translation ("which concepts does the article define" became a
  name containing "define"), answered "not searched" with its query shown.
- **`research`** (`--research-model` with `--research-base-url`, both or neither; `crates/ceek-enrich/src/research.rs`)
  runs the deep-research system's own binary, `dr deep-research --search-source corpus` (beside `ceek-enrich`, or
  `CEEK_DR_BIN`), not a DR crate linked into the door. Each run gets a data root of its own under
  `<data root>/research/<id>/`: `indexes/<corpus>` links to the installed index and `config.toml` names the model
  (draft and judge) and the index's own embedding model, so what the DR writes (its run dir, its estate cache)
  never lands among the engine's indexes. The embeddings go to the chat service unless
  `--research-embed-base-url` names another (handed to the DR as `SOVEREIGN_DR_EMBED_URL`): llama.cpp serves chat
  and embeddings as two servers. The budget is the DR's smallest useful one: one round, two searches,
  six fetches. A run takes minutes, longer than a host waits on one tool call and longer than Open WebUI shows a
  progress notification, so the door runs it as a **task**: the first call (`corpus`, `question`) returns a
  `task` id at once, and each later call with that `task` answers `running` (seconds so far, the DR's last log
  line) or the result. The same function is the CLI verb `ceek-enrich research`, which waits and prints progress.
  The result's grade is `research`, said first in its text: not one of the four answer words. Every quote the
  report cites in its body (scripts/flow.sh's rule, a comma or stop inside the marks dropped) is aligned against
  the record's stored texts as `/oicp/v1/align` aligns (the lexical candidates and every text holding the words,
  read by `quote_align`); an aligned quote carries the `[cite:...]` token of the pinned claim whose span holds
  the place it aligned to (or, failing that, overlaps it most, said as "part of the quote"), and the rest are
  marked UNALIGNED. The result also names the run's wall time and model calls and tokens (`dr` counts them where
  every call crosses, `dr_provider::meter`). A model service off this machine is not declared on this machine,
  and the DR refuses it (its judge is local). Live on 2026-12-06, wessex-hoard-doc, Qwen4-35B-A3B served by
  llama.cpp with no embeddings (the DR degrades by name: keyword search, verbatim binder, document order):
  "How is the dating of Aldfrith's Series Y sceattas contested, and what evidence does each side rely on?" took
  318.5 s and 149 model calls (52,767 prompt and 7,187 completion tokens); its report cited 4 quotes, all 4
  aligned and carried a token, and `check` held sentences citing those tokens. The report also marks two of its
  own sentences "[refuted by the evidence]": its prose is the model's and is not held. The keyword-only
  `dr-local.sh` run of that question held one chunk in its evidence window. On 2026-12-07 it ran with
  embeddings (Qwen3-Embedding-0.6B served by a second
  llama.cpp server, `--research-embed-base-url`; both records rebuilt with it, not with `embed-double`'s constant
  vector): no DEGRADED warning, the window held six chunks, among them both sides of the dispute (Halstead's
  die-link, Ferreira's hoard context), and the binder's cosine locate admitted a subset of the window per claim.
  It took 1,095.5 s and 752 chat plus 138 embed calls (472,587 prompt tokens), because the binder now judges each
  located span; the report quoted nothing in its body, so nothing was aligned. On sep-consciousness-doc, "What are
  the main objections to higher-order theories of consciousness, and who raises them?" took 2,292.0 s and 1,601
  chat plus 163 embed calls (1,563,500 prompt tokens) on a model service shared with other work: 3 quotes, all 3
  aligned, 2 carried a token; 21 of the report's 276 claims passed the audit. The DR's flags bound rounds,
  searches and fetches, not the audit's calls, which grow with the claims and the window. The meter now counts
  calls by stage and audit step (`model_calls.by_stage`). In that SEP run 1,209 calls were the binder's per-span
  judge, which judged nearly every one of the 14 chunks for each of 101 claims. Another 254 were the
  whole-window judge, about 100 were witness extractions and about 36 were everything else. Since the dr-lean
  change, the binder stops once a claim has its two origins. It also stops a claim that has bound nothing after
  8 span calls, and that cut is named in the verdict set and the report's Verification section. A claim whose
  figures are absent from the evidence is refused before the window judge, not after it. The audit was replayed
  on that run's frozen claims and window (`dr_audit_replay`) with the binder as upstream left it and then as
  changed. The same 16 claims passed in both, at 1,449 and 1,106 chat calls; the span judge went from 1,201 to
  859 calls. Both replays made 142 window-judge calls where the door run made 254. Two lean door runs on
  2026-12-07 took 336 chat calls for the hoard question (752 before; 0 quotes, 0 passes, as before) and 1,687
  for SEP. The SEP writer extracted 313 claims, and 195 of them reached the binder, twice the 101 before; it
  paid 6.2 span calls a claim where the earlier run paid 12. That run quoted 18 times (17 aligned, 7 with a
  token) and passed 20 claims. The cost now follows the number of claims the writer's report makes that the
  window judge supports. Both door runs used a first cut that stopped every claim at 8 span calls, including a
  claim with one origin. The final cut lets such a claim search on, because a shadow replay found a second
  origin at rank 10. The batched span triage stays off: in a shadow replay of 59 claims, filtering on it would
  have cost 9 of the 20 passing claims.
  Those passes were not two sources. The two-source rule counts origins, and an origin is a document:
  "five copies of one page are one origin". Both records are one document each. The estate locator had become
  per chunk, so each chunk counted as its own origin, and two passages of one article passed. The locator now
  carries its document (`estate:<corpus>:<chunk>#<document>`), and chunks of one document are one origin. A
  window holding fewer sources than the rule needs is judged once against the whole window, which still finds
  refutations. No support search follows. Each such claim reads "one source holds this evidence; the
  two-source rule needs two", and the Verification section says so once. On these two one-document records no
  claim can pass. The figure trace now reads "two" in the evidence as it reads "two" in the claim, and it no
  longer takes a chunk number in a bracketed locator for a figure. On the SEP run, claims with an untraced
  figure fell from 116 to 41. Most of the rest cite one chunk for a year that is in another.
  Replayed on the frozen runs, the audit made 393 chat calls for SEP and 215 for the hoard. 176 and 106 of
  those were witness extractions, and the one-source cut now comes before the extraction too. Fresh door runs on
  2026-12-07 made 320 chat calls for SEP, against 1,601 at first: 290 window judges and 30 writer calls. SEP
  quoted 35 times, 34 aligned and 16 with a token. The hoard run made 141 chat calls (752 at first) and quoted
  nothing. Neither passed a claim; SEP refuted 48 and the hoard 22. The whole-window judge is now nearly all of
  the cost (96% of SEP's prompt tokens). Narrowing it to the cited and the 3 nearest chunks
  (`SOVEREIGN_DR_AUDIT_JUDGE_CHUNKS=4`) cut its prompt tokens by 57–67% on replay. It also changed 19 SEP and
  12 hoard verdicts between refuted and unverified. On the hoard, 10 of the 12 were new refutations of
  connective sentences ("The two arguments therefore cannot be evaluated in isolation") that looked
  contradicted once their context was missing.
  So the judge keeps the whole window by default. `dr deep-research --max-calls N`, or `max_calls` on the
  door's `research`, caps a run: past N model calls the audit judges no further claim. Those claims are
  never-ran, and the Verification section counts them under the cap. The writer is never cut.
  The claim splitter reads the verify endpoint's sentence grammar for abbreviations: a stop before a lower-case
  word or another stop, after an initial, after "No." or "p." before a number, or after a capitalised word with
  no vowel ("Mr.", "St.") before a name, ends no claim. The Federalist run had cut "while No. 10 manipulates"
  into two claims; split again from its composed report (`dr_audit_replay --split`), it gives 301 claims and no
  such halves, against 337 claims and 50 halves before. The figure trace no longer reads the pronoun "one" as
  the figure 1 ("the answers one gives", "one cannot", "a difference of structure, one of degree"); the count
  stays one ("one of the two mints", "one mint").
  The audit reads every citation form the writer uses as a handle: `[Source: estate-1]`, a bare `[estate-1]`, a
  chunk locator `[estate:<corpus>:65]` (with or without its document fragment), and several in one span
  (`[Source: estate-1; Source: estate-5]`); a sentence citing in any of them keeps its own citation rather than
  inheriting its paragraph's. On the frozen runs (`dr_audit_replay --handles-only`, no model) 5 of the 17 hoard
  claims refused "no citation handle" and 9 of the other hoard run's 14 handle refusals now resolve, and the 16
  SEP claims citing one of 5 locators now name that chunk; the rest carry no citation at all (gap texts carried
  from a round). The writer's prompts named the handle as `[Source: ev-N]` while an estate window labels its
  chunks `estate-N`, and the Federalist writer cited `[Source: ev-8]` for `estate-8`; they now say
  `[Source: <id>]`, the id as the evidence block labels it.
  Every record measured so far was one document, so the two-source rule could pass nothing on it.
  `titanic-collision-doc` is the cheapest record that can test it: two survivors' accounts of the night the
  Titanic struck the iceberg, Lawrence Beesley's (1912, ch. III) and Archibald Gracie's (1913, ch. II), each
  under 30 KB, public domain, neither citing the other, shipped beside the recipe in `accounts/`. A markdown
  `[acquire] path` that is a folder is read as one document per `.md` file, each with its own `file://` URL,
  so `ceek-enrich install titanic-collision-doc --index-only` indexes 47 chunks from 2 documents.
  The first door `research` run on it (2026-12-07, "What did passengers experience aboard the Titanic between
  the collision with the iceberg and the lowering of the lifeboats, and on which points do the two survivors'
  accounts agree?") took 1,199 s and 179 chat plus 75 embed calls, and did not test the rule. Its window held
  chunks of both documents, but the round draft told each account in turn and stated nothing as both
  authors' report; the round audit bound no claim to two origins (21 to none, 8 to Beesley's, 5 to Gracie's)
  and passed none. Then the chat service stopped answering (18:28:08 UTC, connection refused), the composed
  report fell back to the claim-ledger render by name, and 38 report-audit calls failed, so its 43 claims are
  could-not-judge; 6 quotes, all 6 aligned, none with a token (an index-only install has no graph).
  A second run (dr-1796673555, same build, asking directly "On which facts about the Titanic's collision and
  sinking do Beesley's and Gracie's accounts agree: the time, the weather and sea, the iceberg, the lifeboats,
  the ship's final moments?") took 4,624 s on a model shared with other jobs: 2,168 chat calls (none failed),
  372 embed calls, 157 quotes of which 156 aligned. It found two defects, both fixed with a test watched
  failing: the round-1 draft prompt never carried the question, so the round draft again told each account in
  turn; and the claim splitter never closed a paragraph that ended in a full stop, so every untagged sentence
  took the draft's last citation. The composed report did state agreement, in a section of its own, and
  passed nothing: of 385 claims, 47 refuted, 81 bound one origin, 199 none, and none bound two. The cause is
  the claim's shape, not the evidence. The report wrote agreement as a claim about both authors ("Both
  accounts converge on…", "Beesley reports … [ev-3], and Gracie independently confirms … [estate-2]"); 65
  such claims cited one document only, and the 9 that cited both were compounds. The binder asks each passage
  on its own whether it supports the whole claim, and no single passage supports a claim about both authors.
  A replay over the run's own window (`dr_audit_replay` on eight written claims) shows it: "Immediately after
  the collision there was no commotion or alarm in the corridors [ev-3][estate-2]" passed on both documents,
  the first pass on two sources, and both texts do say it (Beesley: "no cry in the night; no alarm given";
  Gracie: "looked out into the corridor … there was no commotion whatever"). "Both Beesley and Gracie report
  that the engines stopped after the collision", with the same citations, bound neither. The same replay
  shows why the binder cannot check who said what: a passage carries no author, so "Beesley reports that the
  engines stopped" bound Gracie's document and not Beesley's. Two false statements were refuted, as they
  should be: the band playing "Nearer My God to Thee", and a rough sea with a strong wind.
  Three changes followed, each with a test watched failing. First, the audit now refuses a claim about what
  several sources say ("both accounts…", "converge", "independently confirms") before any call. The reason
  it gives names the shape that can pass: the shared fact, citing each source. The writer contract and the
  round draft now ask for that shape. Second, the span judge is shown the chunk's heading line, which is the
  document title ingest puts on every chunk, and each account's title now names its author. Third, a
  section's length is derived from at most its share of the window. Ten sections over one 11-chunk window had
  written 13,251 words, and that is where the 2,168 calls came from: 385 claims at about 5.6 calls each.
  The fresh run with all three (dr-1796680019, door `max_calls` 600, a new install) took 802 s and 600 chat
  calls (none failed) plus 123 embed calls. It wrote 5,919 words and 158 claims; 76 quotes, all aligned. The
  cap stopped the audit with 84 claims unjudged, recorded as never-ran. Of the 74 judged: 1 passed, 4
  refuted, 69 could-not-judge, 11 of them refused as agreement framing. 21 bound one origin, and every one
  bound its own author's account. The pass is "The atmosphere was quite cold" [Gracie], bound to both
  documents. Both texts say it: Gracie, "The atmosphere was quite cold"; Beesley, "no wind to beat the cold
  air through our clothing" and "the cold of that night". The claim is a fragment: the splitter cut Gracie's
  quotation at "brightly.". After the run the chat service stopped answering (connection refused on 28081),
  so the 84 never-ran claims were not judged in the run. When the service was back, `dr_audit_replay` judged
  them over the run's window: 509 chat calls (none failed), 677 s. None passed and 4 were refuted, each for
  the writer's own inference ("The force of this statement lies in its inversion of expectation"). 80 were
  could-not-judge: 26 single-origin, each bound to its own author's account; 29 with no origin; 11 refused
  as agreement framing; 7 with no citation. Across the run and the replay that is one pass in 158 claims.
  The report mostly quotes one man at a time, and a quotation from one account has only one source.
  A sentence with no citation of its own had taken its paragraph's last citation (the t6b rule), so it was
  judged against a chunk its writer never named. "After feeling the collision, Gracie immediately sought
  the object…" took a chunk of Beesley's account that way and was refuted. The splitter now gives an
  uncited sentence no citation, and the ref-required stage records it as could-not-judge, "no citation
  handle" (`an_uncited_sentence_borrows_no_citation`).
- **Tested:** `crates/ceek-enrich/tests/mcp_door.rs` drives a host's whole turn over stdio, and a `research` task
  against a stand-in `dr` (a pinned quote aligned and cited, one aligned with no pin, one unaligned, one in
  Sources not counted, the token reopened by `check`). Open WebUI v0.12.5 (the
  image on this machine, host network) verified the door as an MCP tool server on 2026-12-03 and listed its five
  tools. On 2026-12-04, in Open WebUI's own chat page (driven by Playwright) with Qwen4-35B-A3B served by
  llama.cpp: asked of the citations demo's record what the server's connection timeout is, the model called
  `corpora`, `grammar`, `ask` and `check`, answered from the graph with the line `int timeout = timeout_read;` and
  its token, `check` held that sentence, and its two sentences about what the record does not say were marked
  uncited, which the model reported. Asked of sep-consciousness which philosophers named David it discusses, it
  listed the eight the graph holds and said no row carried a token. Its turns through `ceek/<corpus>` models
  answered as above.
- **Which route a first user gets, from principles (2026-12-06).** The turn route (`ceek/<record>`) has no switch
  and cannot answer from memory: the reply is the engine's receipt, and no model writes it. So it is the
  default in `CONNECT_A_CHAT_APP.md`. The tools route depends on the host turning the tools on. Open WebUI
  v0.12.5's source: the server runs only the tools a request's `tool_ids` names, and its chat page fills those
  from a model's `meta.toolIds` when the model is chosen (`Chat.svelte` `setDefaults`, filtered to the ids in
  `GET /api/v1/tools/`, where an MCP server is `server:mcp:<id>`); `POST /api/v1/models/create` stores such a
  preset. Tried on 2026-12-06 in its chat page (Playwright, a fresh Open WebUI on its own port, the door over
  the rebuilt wessex-hoard-doc and sep-consciousness-doc, Qwen4-35B-A3B): a new chat with `cec/wessex-hoard-doc`,
  nothing switched on, answered with the rows, quotes, tokens and link. The preset held when picked in the model
  menu (`tool_ids: ["server:mcp:cec"]`; the model called `corpora`, `grammar`, `ask`, `check` and answered from
  the rows with their tokens) and on New Chat with the preset as the default model (sep-consciousness-doc: Hume
  and Chalmers, held by `check`). It did not hold for the first chat on a page just loaded, with the preset as
  default or opened by `?models=` (`tool_ids: []`; the preset's system prompt made the model say the tools were
  missing), nor when another preset was picked in that same page afterwards (Open WebUI keeps a default it
  thinks the person turned off). A plain chat model with no preset answered from an earlier chat through Open
  WebUI's own chat search. With the receipt line in the `ask` text and the server instructions, the picked
  preset began its reply with the receipt (word, query in words, each row's quote and token, what was searched,
  the link) and then its own answer; before them it wrote only its own prose. A second `check` in that chat
  overflowed the 32k context (34,043 tokens) while `check` handed back the query's rows again; it now counts
  them and leaves them in the receipt.
- **What no installed graph has yet:** a read pin. None of the 258 graphs under the data root on 2026-12-04
  carries `__document_read_pin`, so their rows carry no token and nothing they return can be reopened; most also
  keep no documents (`checkable` false). Tokens come from graphs resolved by the current `resolve`, like the demos'.
  Rebuilding the graphs from their recipes is §7.1 and §7.3.
- **Install builds the graph** (§7.1; `crates/ceek-enrich/src/full_install.rs`). `ceek-enrich install <id>` takes a
  recipe file, an installed id or a shipped id (`crates/corpus-engine-recipes`, which ships `wessex-hoard-doc` with
  its source beside it, and `sep-consciousness-doc` without its text: Stanford forbids redistributing SEP text, so the
  user gives it as `--param source=<file>`, and install without it refuses, naming the parameter and where the text
  comes from). For a recipe the document reader reads it runs every
  step through to a pinned graph (ingest, init with the reader written into config.json, extract retrying failed
  windows then `--full --resume` then `--finalize`, resolve, ontology export) and, run again, resumes: a stamped
  index is kept, a done read is not asked again, resolve and export rerun only when the read changed (`--index-only`
  stops after the index, as install did before; the demos that drive the read themselves pass it). The reader
  and embedder come from `--reader-model`/`--reader-base-url`/`--embed-model`/`--embed-base-url` or one models
  file (`--models`, `$CEEK_MODELS`, else `~/.config/ceek/models.toml`); a missing one is named with its flag.
  `corpora` says per record whether its graph is `pinned`, and for one with no graph or no pins either `build`
  (the one command) or `build_note` (why no install gives it tokens: no recipe, or one the document reader does
  not read).
- **Who gets in:** a process on this machine, as the ported framing decides it (loopback peer and name, no page of
  another origin). A chat app in a container is not one: on podman's default network its request comes from the
  host's LAN address. `--token-file <path>` lets in a request that carries the token in that file as its bearer key
  (made, owner-only, when the file does not exist; `crates/ceek-enrich/src/door_access.rs`); a page of another origin
  is refused even with it, and the door will not listen off loopback without one. Open WebUI v0.12.5 on podman's
  default network, its connection's auth set to Bearer with the token, verified the door on 2026-12-04 and listed
  its five tools; with no key it could not connect.

## 7. What the system owes the layer

Each is general, not about one record:

1. **A recipe is all it takes.** Installing a recipe and reading it rebuilds the graph, with no script beside it.
   Graphs that pass their bars ship as recipes anyone can install by id.
2. **Every graph sits behind the same door.** Each record states, cheaply and without a query: how much has been
   read, its versions with their dates, and its custody. A record with no graph (a search-only corpus) is either
   offered as search with its answers marked unverified, or listed as having no graph.
3. **Every answer carries its own proof.** Every claim a query returns carries the token that cites it. A package
   stands beside every published graph, so any answer can be handed on and checked. A kept question is an engine
   verb, run after each update: built (`keep`, `kept`, the door's `ask` with `keep` and `changed`; §6). The
   update reads the graph again before the kept questions run, so a kept answer follows the source (§6, "The
   graph after an update"); without a reader the update says the graph is behind.

## 8. For the operator

- Which of the documents' first users the layer serves first: one person on one machine (`EVIDENCE_GOALS.md`), a
  group lending one chat app (`svrn-docs/rings/current/SVRN_IN_SVRNGS.md`), or an organisation behind a sign-in
  (`FIVE_PROGRAMS.md` §2b).
- Whether a search-only record is offered through the door. Yes (operator, 2026-12-20): `ceek ask` answers one
  from its passages (`crates/ceek-enrich/src/ask_text.rs`, 2026-12-21). The door's own `ask`, for a chat app,
  does not yet.
