; C symbol definitions (added 2026-11-07; upstream has no C grammar).
; Uniform capture names: @definition + @name, as the other languages.
; A definition only: a prototype (`int f(void);`) or a forward
; `struct s;` has no body and is not captured.

(function_definition
  declarator: (function_declarator declarator: (identifier) @name)) @definition
(function_definition
  declarator: (pointer_declarator
    declarator: (function_declarator declarator: (identifier) @name))) @definition
(function_definition
  declarator: (pointer_declarator
    declarator: (pointer_declarator
      declarator: (function_declarator declarator: (identifier) @name)))) @definition
(struct_specifier name: (type_identifier) @name body: (field_declaration_list)) @definition
(union_specifier  name: (type_identifier) @name body: (field_declaration_list)) @definition
(enum_specifier   name: (type_identifier) @name body: (enumerator_list)) @definition
(type_definition  declarator: (type_identifier) @name) @definition
