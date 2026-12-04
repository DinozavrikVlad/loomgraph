; A container bound to a name is a type, `const Runner = struct { … }`, and
; a function inside it is its method. A function with no body (`extern`)
; is not a definition. A constant is a `const` or `var` of the file or a
; container whose value is a literal.
(variable_declaration
  .
  (identifier) @name
  [
    (struct_declaration)
    (enum_declaration)
    (union_declaration)
    (opaque_declaration)
  ]) @definition.type
(function_declaration name: (identifier) @name body: (block)) @definition.function
(source_file
  (variable_declaration
    .
    (identifier) @name
    [(integer) (float) (string) (boolean)]) @definition.constant)
(struct_declaration
  (variable_declaration
    .
    (identifier) @name
    [(integer) (float) (string) (boolean)]) @definition.constant)

(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (field_expression
    object: (identifier) @owner
    member: (identifier) @name)) @reference.call
(call_expression
  function: (field_expression
    object: (_) @receiver
    member: (identifier) @name)) @reference.call
