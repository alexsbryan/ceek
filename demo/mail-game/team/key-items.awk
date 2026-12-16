# key-items.awk : a key's "Rests on" lines, one item per line. A bullet's
# indented continuation lines join it, so a filter on the item's label
# ("Not part of the answer:", "Traps:") holds for the whole item; desk q10's
# near misses on such continuation lines (kitchen-l esvl/449, 466) reached the
# ceiling while the label's own line was dropped.
/^[ \t]+[^ \t]/ && have { sub(/^[ \t]+/, ""); cur = cur " " $0; next }
{ if (have) print cur; cur = $0; have = 1 }
END { if (have) print cur }
