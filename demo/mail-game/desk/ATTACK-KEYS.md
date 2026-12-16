# The investigation desk: attacking the keys

Another writer wrote questions and answer keys over 16 Enron mailboxes (read
demo/mail-game/desk/WRITE-KEYS.md first: the collection, the unfair features
and the key format). A system will be graded against these keys, so a wrong
or incomplete key corrupts the test. Your job is to break them.

For each key you are given (demo/mail-game/desk/keys/q<N>.md):

1. Read the question cold, as the asker. Is it a real task of the job, and
   does it read the way that person would ask it? Is it clear what a right
   answer must contain?
2. Hunt for what the key missed, by your own searches over the 16 mailboxes
   (grep, find, sed; other spellings, addresses, subjects, quoted copies,
   other folders and mailboxes): an earlier "first", another person who
   knew, a later email that changes the outcome, a number the arithmetic
   left out, an email that breaks an absence claim, a premise that was
   actually true.
3. Check each Must name item and each Trap against the mail it cites.
4. Check each unfair feature it claims is real.

Then fix the key in place: correct the Answer, Must name, Traps and Rests on,
and add a section at the end:

    ## Attack

    - <what you checked, with the commands> ... <what you changed, or "held">

If a question cannot be keyed correctly (the mail does not settle what the
key claims and the question cannot be repaired by rewording), rewrite it so
it can, keeping its job and at least two unfair features, and redo the key;
update its questions-<N>.tsv line to match.

Do not look at demo/mail-game/runs or team, the ceek door or ceek-enrich.
Write only the keys and questions files you were given and scratch under
/tmp/claude-1000/s/019308764745/scratchpad/attack-<N>/.

Reply briefly: per key, held or changed, and what changed.
