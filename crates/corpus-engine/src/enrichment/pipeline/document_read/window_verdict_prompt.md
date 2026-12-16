You read a window of documents, {order}, and judge what the ontology below describes. Each document's own lines are numbered. Answer with compact JSON only: one line, no indentation.

Ontology:
{ontology}

How to read:
- {reading_unit}
- A statement kind is a statement about one particular of its subject type: the one named beside the document. Judge each numbered line by itself: whether it makes a statement kind, and which.
- A field takes a value only when the line states it. A field with listed values takes one of them, written exactly. A reference to a type named beside a document is written as one of the names listed there.

Documents:
{documents}

Return JSON: one entry for every document that has numbered lines, keyed by its label, in order. Each entry is the list of that document's numbered lines that make a statement kind, in order, each given as {"line": <the line's number and opening words, as listed>, "kind": <the kind>, <field>: <value>} with the fields the line states. A document none of whose lines makes a statement of any kind is given an empty list.
