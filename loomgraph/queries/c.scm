(function_definition
  declarator: [
    (function_declarator declarator: (identifier) @name)
    (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))
  ]) @definition.function
(struct_specifier name: (type_identifier) @name body: (_)) @definition.type
(union_specifier name: (type_identifier) @name body: (_)) @definition.type
(enum_specifier name: (type_identifier) @name body: (_)) @definition.type
(type_definition declarator: (type_identifier) @name) @definition.type
(translation_unit (preproc_def name: (identifier) @name) @definition.constant)
(translation_unit (preproc_function_def name: (identifier) @name) @definition.macro)

(call_expression function: (identifier) @name) @reference.call

(preproc_include path: (string_literal) @path) @import
