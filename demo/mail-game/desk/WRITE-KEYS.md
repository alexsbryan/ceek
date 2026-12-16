# The investigation desk: writing questions and their keys

You write two questions a working person would really ask of a company's
email, and the answer key for each. A question-answering system will later
be tested on them; you will never see it, and you must not look at it
(nothing under demo/mail-game/runs or team, no ceek door, no ceek-enrich).

The test is meant to be the hardest one we can make, not a fair one. But
every question must be grounded: a real task of the job named below, about
a matter that really is in this mail, with a key that is complete and
correct. A hard question with a wrong key is worthless.

## The collection

Exactly these 16 Enron mailboxes, as raw files (one email per file):

~/.svrnmesh/corpora-staging/enron/maildir/<user>/<folder>/<n>.

users: kitchen-l dasovich-j steffes-j shapiro-r haedicke-m sanders-r
taylor-m lay-k skilling-j delainey-d lavorato-j whalley-g presto-k lokay-m
ward-k causholli-m

Mail in any other mailbox does not exist for this test. The same email often
sits in several mailboxes or folders; it counts once. Search with grep, find
and sed over these folders (grep -ril across all 16 is fine; restrict every
search to them). The asker has the whole collection and no owner: "I" in a
question is the asker in their job, not a mailbox owner, unless the question
says otherwise.

## Your job and numbers

Given in your task: the JOB, its kind of question, the unfair features your
two questions must carry between them, and your question numbers.

## Unfair features (each question carries at least two; name them)

- breadth: the answer needs several mailboxes and many emails;
- absence: "did anyone ever...", "is there any...": the answer must prove a
  negative by an exhaustive search and say what was searched;
- first: the earliest instance; one missed earlier email makes it wrong;
- arithmetic: numbers combined across emails (totals, changes, final terms);
- aliases: people or companies under several names, initials, outside
  addresses, nicknames or namesakes;
- false premise: the question assumes something that did not happen; the
  right answer says so and gives what did happen;
- insider phrasing: asked the way a colleague would ("the Portland thing"),
  without the keywords the mail uses;
- thin evidence: the fact survives only in quoted text, a forward or a
  reply, or the attachment it refers to is absent (and the answer must say
  so);
- conflict: sources disagree; the answer must report both;
- span: the matter runs across many months or years;
- unanswerable: the mail cannot settle it; the right answer says what the
  mail does show and that it cannot tell the rest;
- judgment: who decided, whether something is a request, a promise, a
  privileged communication, a contradiction.

## How to work

1. Explore first. Find matters in this mail that the job would really ask
   about and that have depth (several people, emails, turns). Pick the ones
   you can key completely.
2. Write the question in the asker's own words: a sentence or two, as they
   would type it to a research assistant. No hints of folder names or file
   numbers. It may give a date context ("as of March 2002").
3. Establish the answer exhaustively. For every "every", "first", "who knew"
   or absence claim, run the searches that settle it (several spellings,
   names, addresses, subjects) and record them in Effort. If you cannot
   establish it, change the question.
4. Size: the Must name list has 3 to 8 items, each one gradeable on its own.
   A long set may be one item: "at least 6 of these 9: ...".

## The key file

Write demo/mail-game/desk/keys/q<N>.md for each of your two numbers:

    # Q<N> (<job>). <the question>

    <one paragraph: what the asker needs and how the answer is to be read
    (time zone, what counts as one message, scope)>

    ## Unfair

    - <feature>: <how this question carries it>

    ## Answer

    <the full answer, with dates, people and file paths as user/folder/n.>

    ## Must name

    - <item> ...
    - (optional) <item> ...

    ## Traps

    - <a wrong answer a careless reader would give, and why it is wrong>

    ## Rests on

    - <every file the answer rests on, as user/folder/n., grouped; one copy
      per email, with the other copies noted>
    - Not part of the answer: <near misses and trap files>

    ## Effort

    - <the searches run, with the commands, and what they showed>

And write demo/mail-game/desk/questions-<N>.tsv for each number: one line,
tab-separated: enron-desk, <job>, <the question>.

Write nothing else outside /tmp/claude-1000/s/019308764745/scratchpad (scratch
under keys-<N>/ there).

Reply briefly: per question, the question, its unfair features, the size of
the Rests on list, and anything you are less than sure of in the key.
