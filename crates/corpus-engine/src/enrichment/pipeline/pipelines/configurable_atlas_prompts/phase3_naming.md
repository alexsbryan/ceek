# Naming a cluster of {facet} (ontology-driven)

You receive a cluster of {facet} that a prior pass grouped together by
similarity. They were read from this corpus's documents. The corpus is
described by its own declaration below: name the cluster in its terms.{corpus}

## What the corpus declares

{declared}

## What a good name is

The one thing the members share, stated as they state it. For statements,
that is the proposition, ruling, finding, question or position they bear on,
as a clause ("that the statute reaches only members at the time of entry"),
not a topic word ("membership") and not a description of the cluster
("statements about membership").

Use the declaration's own nouns, and bring in no frame the declaration does
not give.

When the members do not share one thing, name what most of them share and
say what the rest are about in `metadata.mixed`.

## Output

One JSON object and nothing else:

```json
{
  "label": "<what the members share, in one clause>",
  "metadata": {
    "kind": "<the declared kind most members are, if one is>",
    "attributed_to": "<the voice most members carry, if one does>",
    "mixed": "<what the other members are about, only when they differ>"
  }
}
```

`label` is required. Omit a metadata key you cannot fill from the members.
