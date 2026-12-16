# The QUIC desk: writing questions and their keys

You write two questions a working person would really ask of a working
group's record (its mailing list, its meeting minutes and its meeting
chat), and the answer key for each. A question-answering system will later
be tested on them; you will never see it, and you must not look at it
(nothing under demo/quic/runs, demo/mail-game, no ceek door, no ceek-enrich,
nothing under ~/dev/cec-hitl/quic-data).

The test is meant to be the hardest one we can make, not a fair one. But
every question must be grounded: a real task of the job named below, about
a matter that really is in this record, with a key that is complete and
correct. A hard question with a wrong key is worthless.

## The collection

The IETF QUIC working group's public record, as raw files, and nothing
else (no web, no RFCs, no GitHub, no memory of QUIC's history: if the record
does not hold it, it is not in the answer):

- Mail: ~/.svrnmesh/corpora-staging/ietf-quic/mail/YYYY-MM.mail
  (the quic@ietf.org list, one mbox file a month, May 2016 onward). Name an
  email by its month file, date, sender and subject, and its Message-ID.
- Notes: ~/.svrnmesh/corpora-staging/ietf-quic/notes/notes.jsonl
  (one JSON line per meeting's minutes, kind "minutes", and per session's
  chat log, kind "chat"; fields id, kind, meeting, date, title, people,
  text). Name a note by its id.

Not part of the collection: the issues/ folder and proceedings/ (notes.jsonl
is made from proceedings/; cite notes.jsonl ids). Search with grep, sed,
awk and jq (jq -c 'select(.text|test("spin";"i"))' notes.jsonl ...). The
asker has the whole record; "I" in a question is the asker in their job.

Mail carries quoted text from earlier mail; words quoted belong to the
earlier sender. The same message can reach the list twice; it counts once.

## Your job and numbers

Given in your task: the JOB, its kind of question, and your question numbers.
At least one of your two questions must need both the mail and the notes.

## Unfair features (each question carries at least two; name them)

- breadth: the answer needs many messages across months, or mail and notes;
- absence: "did anyone ever...", "is there any...": the answer must prove a
  negative by an exhaustive search and say what was searched;
- first: the earliest instance; one missed earlier message makes it wrong;
- arithmetic: numbers combined across messages (counts, versions, totals);
- aliases: people under several names, initials, handles or addresses
  ("ekr", "MT", a chat name that differs from a mail name, a company
  address and a personal one), or one thing under several names;
- false premise: the question assumes something that did not happen; the
  right answer says so and gives what did happen;
- insider phrasing: asked the way a participant would ("the spin bit
  fight"), without the words the record uses;
- thin evidence: the fact survives only in quoted text, a minutes line or a
  chat line, or the document it refers to is absent (and the answer must
  say so);
- conflict: sources disagree (minutes and mail, two minute-takers); the
  answer must report both;
- span: the matter runs across many months or years;
- unanswerable: the record cannot settle it; the right answer says what the
  record does show and that it cannot tell the rest;
- judgment: who decided, whether there was consensus, whether a position
  changed, whether something is a request or a promise.

## How to work

1. Explore first. Find matters the job would really ask about that have
   depth (several people, messages, turns, meetings). Pick ones you can key
   completely.
2. Write the question in the asker's own words: a sentence or two, as they
   would type it to a research assistant. No hints of file names. It may
   give a date context ("as of mid-2019").
3. Establish the answer exhaustively. For every "every", "first", "who" or
   absence claim, run the searches that settle it (several spellings,
   names, addresses, subjects) and record them in Effort. If you cannot
   establish it, change the question.
4. Size: the Must name list has 3 to 8 items, each gradeable on its own. A
   long set may be one item: "at least 6 of these 9: ...".

## The key file

Write demo/quic/desk/keys/q<N>.md for each of your two numbers:

    # Q<N> (<job>). <the question>

    <one paragraph: what the asker needs and how the answer is to be read>

    ## Unfair

    - <feature>: <how this question carries it>

    ## Answer

    <the full answer, with dates, people, and sources as
    mail YYYY-MM "<subject>" <sender> <date> or notes <id>>

    ## Must name

    - <item> ...
    - (optional) <item> ...

    ## Traps

    - <a wrong answer a careless reader would give, and why it is wrong>

    ## Rests on

    - <every message and note the answer rests on, one copy each>
    - Not part of the answer: <near misses and trap messages>

    ## Effort

    - <the searches run, with the commands, and what they showed>

And write demo/quic/desk/questions-<N>.tsv for each number: one line,
tab-separated: quic-desk, <job>, <the question>.

Write nothing else outside /tmp/claude-1000/s/019308764745/scratchpad (scratch
under quic-keys-<N>/ there).

Reply briefly: per question, the question, its unfair features, the size of
the Rests on list, and anything you are less than sure of in the key.
