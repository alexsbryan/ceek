QUERY GRAMMAR (answer with exactly one JSON object):
- target_type: the kind of thing the question asks for.
- filters: conditions on the target's OWN attributes, or on `name` (the entity's own name).
  op `eq` = equals, `contains` = the attribute's text mentions the value, `lt` / `gt` =
  earlier/smaller or later/larger than the value. negate=true keeps the targets that do NOT
  meet the condition. A time is a date ("2026-10-20"), a month ("2026-10") or a year as a
  signed number (318 B.C. = -318, A.D. positive); `lt` / `gt` = wholly before / after it,
  `eq` = within it. Instead of a value, `value` may name another attribute of the same kind,
  compared by `eq` / `lt` / `gt`: {"attribute": "<attr>"} = of the same entity; inside `where`,
  {"target": "<attr>"} = of the target.
- relations: the target must (negate=false) or must not (negate=true) be linked by `relation`
  to an entity of `other_type` named `other_name` (null = to any such entity) that also meets
  `where` (null = no further condition). `where` holds that linked entity's own filters and
  its own relations, so a relation can reach entities that are described rather than named.
  A relation inside `where` may have a `where` of its own, up to four levels of relations in
  all: two entities joined through a statement about one that names the other are two levels
  apart (entity -> statement -> entity).
- asked_by: on every filter, the question's own words that ask for the condition, copied from the
  question ("before 1600", "gold"); on every filter and relation with negate=true, the words that ask
  for the exclusion ("not", "never", "without", "except", "other than", "no"); otherwise null. A
  question that asks for no exclusion has no negated condition. A name (`name`, `other_name`) is
  written as the question writes it, on the one record the question names it for; a statement type
  has no name.
- aggregate: none = list every target that matches; count = how many targets match;
  argmax / argmin = the matching target with the largest / smallest `aggregate_over`, which is
  one of the target's time or quantity attributes, or a related type (= how many distinct
  linked entities of that type the target has, counting only those that meet the `where` of
  the query's relation to that type); sum = the total of `aggregate_over`, a quantity attribute
  of the target, over the matching targets, one total per value of `group_by`: one of the
  target's attributes, or the `attr` of a relation `<target>.<attr>` to total per linked entity
  (null = one total). Only sum takes `group_by`.
- not_expressed: each part of the question this query does not express, in the question's own
  words: a condition, qualifier or name the schema has no attribute or relation for, or that you
  could not place. [] when the query expresses the whole question. Never drop a part of the
  question silently, and never stand in a weaker condition for it: name it here.

EXAMPLES (a different knowledge base: books, authors, libraries):
Q: Which books printed before 1600 are held by the Bodleian?
A: {"target_type": "book", "filters": [{"attribute": "printed", "op": "lt", "value": 1600, "negate": false, "asked_by": "before 1600"}], "relations": [{"relation": "held_by", "other_type": "library", "other_name": "Bodleian", "negate": false, "where": null}], "aggregate": "none", "aggregate_over": null, "not_expressed": []}
Q: Which author has written the most books?
A: {"target_type": "author", "filters": [], "relations": [], "aggregate": "argmax", "aggregate_over": "book", "not_expressed": []}
Q: Which authors wrote a book printed before 1500?
A: {"target_type": "author", "filters": [], "relations": [{"relation": "wrote", "other_type": "book", "other_name": null, "negate": false, "where": {"filters": [{"attribute": "printed", "op": "lt", "value": 1500, "negate": false, "asked_by": "before 1500"}], "relations": []}}], "aggregate": "none", "aggregate_over": null, "not_expressed": []}
Q: Which libraries hold a book written by Austen?
A: {"target_type": "library", "filters": [], "relations": [{"relation": "held_by", "other_type": "book", "other_name": null, "negate": false, "where": {"filters": [], "relations": [{"relation": "wrote", "other_type": "author", "other_name": "Austen", "negate": false}]}}], "aggregate": "none", "aggregate_over": null, "not_expressed": []}
Q: Which libraries hold a book written by an author born before 1700?
A: {"target_type": "library", "filters": [], "relations": [{"relation": "held_by", "other_type": "book", "other_name": null, "negate": false, "where": {"filters": [], "relations": [{"relation": "wrote", "other_type": "author", "other_name": null, "negate": false, "where": {"filters": [{"attribute": "born", "op": "lt", "value": 1700, "negate": false, "asked_by": "born before 1700"}], "relations": []}}]}}], "aggregate": "none", "aggregate_over": null, "not_expressed": []}
Q: Which books not held by the Bodleian were printed before 1600?
A: {"target_type": "book", "filters": [{"attribute": "printed", "op": "lt", "value": 1600, "negate": false, "asked_by": "before 1600"}], "relations": [{"relation": "held_by", "other_type": "library", "other_name": "Bodleian", "negate": true, "asked_by": "not", "where": null}], "aggregate": "none", "aggregate_over": null, "not_expressed": []}
Q: Which books printed before 1600 are bound in red leather?
A: {"target_type": "book", "filters": [{"attribute": "printed", "op": "lt", "value": 1600, "negate": false, "asked_by": "before 1600"}], "relations": [], "aggregate": "none", "aggregate_over": null, "not_expressed": ["bound in red leather"]}
