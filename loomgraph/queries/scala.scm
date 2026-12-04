; A method with a body: one a trait only declares would make every call by
; that name ambiguous. An object is a type: `Limits.check()` names it.
(class_definition name: (identifier) @name) @definition.type
(object_definition name: (identifier) @name) @definition.type
(enum_definition name: (identifier) @name) @definition.type
(trait_definition name: (identifier) @name) @definition.interface
(function_definition name: (identifier) @name) @definition.function
; A constant: a `val` of an object or of the file, named with a capital.
(object_definition
  body: (template_body
    (val_definition
      pattern: (identifier) @name (#match? @name "^[A-Z]")) @definition.constant))
(compilation_unit
  (val_definition
    pattern: (identifier) @name (#match? @name "^[A-Z]")) @definition.constant)

; `extends Base(1) with Named`: the class it extends, then the traits it
; mixes in.
(_
  name: (identifier) @owner
  extend: (extends_clause
    . type: [
      (type_identifier) @name
      (generic_type type: (type_identifier) @name)
      (stable_type_identifier (type_identifier) @name .)
    ]) @relation.inherits)
(_
  name: (identifier) @owner
  extend: (extends_clause
    "with"
    .
    type: [
      (type_identifier) @name
      (generic_type type: (type_identifier) @name)
      (stable_type_identifier (type_identifier) @name .)
    ] @relation.implements))

(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (field_expression
    value: (identifier) @owner
    field: (identifier) @name)) @reference.call
(call_expression
  function: (field_expression
    value: (_) @receiver
    field: (identifier) @name)) @reference.call
; `new Runner(…)`.
(instance_expression [
  (type_identifier) @name
  (generic_type type: (type_identifier) @name)
]) @reference.call

; `Limits.Max`: a constant read through its object.
(field_expression
  value: (identifier) @owner (#match? @owner "^[A-Z]")
  field: (identifier) @name (#match? @name "^[A-Z]")) @reference.read
