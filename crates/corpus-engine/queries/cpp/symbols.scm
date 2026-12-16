; C++ symbol definitions (added 2026-11-07; upstream has no C++ grammar).
; Uniform capture names: @definition + @name, as the other languages.
; A function's name is as written: `f`, a method `n_layer` in its class, or
; `llama_model::load` defined outside it, or `gemm<block_q4_0, 4, 4>` for a
; template specialization. A namespace is not a symbol: its
; body is most of a file. A prototype or forward declaration is not captured.

(function_definition
  declarator: (function_declarator
    declarator: [(identifier) (field_identifier) (qualified_identifier)
                 (destructor_name) (operator_name) (template_function)] @name)) @definition
(function_definition
  declarator: (pointer_declarator
    declarator: (function_declarator
      declarator: [(identifier) (field_identifier) (qualified_identifier)
                   (destructor_name) (operator_name) (template_function)] @name))) @definition
(function_definition
  declarator: (reference_declarator
    (function_declarator
      declarator: [(identifier) (field_identifier) (qualified_identifier)
                   (destructor_name) (operator_name) (template_function)] @name))) @definition
(class_specifier  name: (type_identifier) @name body: (field_declaration_list)) @definition
(struct_specifier name: (type_identifier) @name body: (field_declaration_list)) @definition
(union_specifier  name: (type_identifier) @name body: (field_declaration_list)) @definition
(enum_specifier   name: (type_identifier) @name body: (enumerator_list)) @definition
(type_definition  declarator: (type_identifier) @name) @definition
(alias_declaration name: (type_identifier) @name) @definition
