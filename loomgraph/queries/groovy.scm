; A method with a body: an abstract one or one an interface only declares
; would make every call by that name ambiguous. A method of the file
; itself, in a script, is a function. A keyword is never a name: where the
; grammar can't read a statement it may take `if (…) {…}` for a call.
(class_declaration name: (identifier) @name) @definition.type
(record_declaration name: (identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.type
(interface_declaration name: (identifier) @name) @definition.interface
(trait_declaration name: (identifier) @name) @definition.interface
(annotation_type_declaration name: (identifier) @name) @definition.interface
(method_declaration
  name: (identifier) @name
  body: (block)
  (#not-any-of? @name "if" "for" "while" "switch" "catch" "synchronized" "return")) @definition.function
; A constant is a field written in capitals.
(field_declaration
  (variable_declarator
    name: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$"))) @definition.constant

(_
  name: (identifier) @owner
  (superclass [
    (type_identifier) @name
    (generic_type base: (type_identifier) @name)
    (qualified_type (type_identifier) @name .)
    (generic_type base: (qualified_type (type_identifier) @name .))
  ]) @relation.inherits)
(_
  name: (identifier) @owner
  (super_interfaces [
    (type_identifier) @name
    (generic_type base: (type_identifier) @name)
    (qualified_type (type_identifier) @name .)
    (generic_type base: (qualified_type (type_identifier) @name .))
  ] @relation.implements))
(_
  name: (identifier) @owner
  (extends_interfaces [
    (type_identifier) @name
    (generic_type base: (type_identifier) @name)
    (qualified_type (type_identifier) @name .)
    (generic_type base: (qualified_type (type_identifier) @name .))
  ] @relation.inherits))

(method_invocation
  function: (identifier) @name
  (#not-any-of? @name "if" "for" "while" "switch" "catch" "synchronized" "return")) @reference.call
(method_invocation
  function: [
    (field_access object: (identifier) @owner field: (identifier) @name)
    (safe_navigation_expression object: (identifier) @owner property: (identifier) @name)
  ]) @reference.call
(method_invocation
  function: [
    (field_access object: (_) @receiver field: (identifier) @name)
    (safe_navigation_expression object: (_) @receiver property: (identifier) @name)
    (safe_chain_dot_expression object: (_) @receiver property: (identifier) @name)
  ]) @reference.call
; A call without parentheses: `println line`, `helper.help 4`.
(command_chain receiver: (identifier) @name) @reference.call
(command_chain
  receiver: (field_access object: (identifier) @owner field: (identifier) @name)) @reference.call
(command_chain
  receiver: (field_access object: (_) @receiver field: (identifier) @name)) @reference.call
(object_creation_expression type: [
  (type_identifier) @name
  (generic_type base: (type_identifier) @name)
  (qualified_type (type_identifier) @name .)
  (generic_type base: (qualified_type (type_identifier) @name .))
]) @reference.call

; `Limits.MAX`: a constant read through its class.
(field_access
  object: (identifier) @owner
  field: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @reference.read
