; ported from commonwealth-ai ingest/crates/corpus-engine/queries/python/symbols.scm@4b029d3d0
; Python symbol definitions.
; Uniform capture names: @definition + @name.

(function_definition name: (identifier) @name) @definition
(class_definition    name: (identifier) @name) @definition
(decorated_definition
  definition: (function_definition name: (identifier) @name)) @definition
(decorated_definition
  definition: (class_definition    name: (identifier) @name)) @definition
