(function_item name: (identifier) @name) @definition.function
(function_signature_item name: (identifier) @name) @definition.function
(struct_item name: (type_identifier) @name) @definition.type
(enum_item name: (type_identifier) @name) @definition.type
(union_item name: (type_identifier) @name) @definition.type
(type_item name: (type_identifier) @name) @definition.type
(trait_item name: (type_identifier) @name) @definition.interface
(mod_item name: (identifier) @name body: (declaration_list)) @definition.module
(macro_definition name: (identifier) @name) @definition.macro
(const_item name: (identifier) @name) @definition.constant
(static_item name: (identifier) @name) @definition.constant

(impl_item
  type: [
    (type_identifier) @name
    (generic_type type: (type_identifier) @name)
    (scoped_type_identifier name: (type_identifier) @name)
  ]) @scope

(impl_item
  trait: [
    (type_identifier) @name
    (generic_type type: (type_identifier) @name)
    (scoped_type_identifier name: (type_identifier) @name)
  ]
  type: [
    (type_identifier) @owner
    (generic_type type: (type_identifier) @owner)
  ]) @relation.implements

(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (field_expression value: (self) @owner field: (field_identifier) @name)) @reference.call
(call_expression
  function: (field_expression value: (_) @receiver field: (field_identifier) @name)) @reference.call
(call_expression
  function: (scoped_identifier path: (_) @qualifier name: (identifier) @name)) @reference.call
(call_expression
  function: (generic_function function: (identifier) @name)) @reference.call
(call_expression
  function: (generic_function
    function: (scoped_identifier path: (_) @qualifier name: (identifier) @name))) @reference.call
(macro_invocation macro: (identifier) @name) @reference.call
; A macro's arguments are tokens to the grammar: `f(`, `self.f(` and `T::f(` in
; them are calls. A call through any other value is not taken: with no type to go
; by, `path.join(` would land on whatever `join` the tree defines.
(token_tree (identifier) @name @reference.call . (token_tree . "("))
(token_tree
  (self) @owner . "." . (identifier) @name @reference.call . (token_tree . "("))
(token_tree
  (identifier) @owner . "::" . (identifier) @name @reference.call . (token_tree . "("))

; A constant is read by its name, which Rust writes in capitals.
((identifier) @name @reference.read (#match? @name "^[A-Z][A-Z0-9_]+$"))
(scoped_identifier
  path: (_) @qualifier
  name: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @reference.read
(struct_expression name: (type_identifier) @name) @reference.call

(use_declaration argument: (_) @path) @import
(mod_item name: (identifier) @path !body) @import.mod
