(function_declaration name: (identifier) @name) @definition.function
(generator_function_declaration name: (identifier) @name) @definition.function
(class_declaration name: (_) @name) @definition.type
(method_definition name: [(property_identifier) (private_property_identifier)] @name) @definition.method
(lexical_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)]) @definition.function)
(variable_declaration
  (variable_declarator
    name: (identifier) @name
    value: [(arrow_function) (function_expression)]) @definition.function)

(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (member_expression object: (identifier) @owner property: (property_identifier) @name)) @reference.call
(call_expression
  function: (member_expression
    object: (this) @owner
    property: [(property_identifier) (private_property_identifier)] @name)) @reference.call
(call_expression
  function: (member_expression
    object: (_) @receiver
    property: [(property_identifier) (private_property_identifier)] @name)) @reference.call
(new_expression constructor: (identifier) @name) @reference.call
(new_expression
  constructor: (member_expression object: (identifier) @owner property: (property_identifier) @name)) @reference.call

(import_statement source: (string (string_fragment) @path)) @import
(import_statement
  (import_clause (identifier) @alias)
  source: (string (string_fragment) @path)) @import
(import_statement
  (import_clause (namespace_import (identifier) @alias))
  source: (string (string_fragment) @path)) @import
(import_statement
  (import_clause (named_imports (import_specifier name: (identifier) @item @alias !alias)))
  source: (string (string_fragment) @path)) @import
(import_statement
  (import_clause (named_imports (import_specifier name: (identifier) @item alias: (identifier) @alias)))
  source: (string (string_fragment) @path)) @import
(export_statement source: (string (string_fragment) @path)) @import
((call_expression
  function: (identifier) @_require
  arguments: (arguments . (string (string_fragment) @path)))
  (#eq? @_require "require")) @import
;; `const { f } = require('./x')`, `const { f: g } = …`, `const x = …`
((variable_declarator
  name: (object_pattern (shorthand_property_identifier_pattern) @item @alias)
  value: (call_expression
    function: (identifier) @_require
    arguments: (arguments . (string (string_fragment) @path))))
  (#eq? @_require "require")) @import
((variable_declarator
  name: (object_pattern
    (pair_pattern key: (property_identifier) @item value: (identifier) @alias))
  value: (call_expression
    function: (identifier) @_require
    arguments: (arguments . (string (string_fragment) @path))))
  (#eq? @_require "require")) @import
((variable_declarator
  name: (identifier) @alias
  value: (call_expression
    function: (identifier) @_require
    arguments: (arguments . (string (string_fragment) @path))))
  (#eq? @_require "require")) @import
(call_expression
  function: (import)
  arguments: (arguments . (string (string_fragment) @path))) @import

; A constant is a top-level `const` that is not a function. A name in capitals
; is read by that name here; others, which a local can carry too, are read
; in `src/ecma.rs`.
(program
  (lexical_declaration
    (variable_declarator name: (identifier) @name) @definition.constant))
(program
  (export_statement
    declaration: (lexical_declaration
      (variable_declarator name: (identifier) @name) @definition.constant)))
((identifier) @name @reference.read (#match? @name "^[A-Z][A-Z0-9_]+$"))
(member_expression
  object: (identifier) @owner
  property: (property_identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @reference.read

; A CSS class named in code: `el.classList.add("open")`,
; `document.querySelector(".card")`. The program splits the string into
; classes.
(call_expression
  function: (member_expression
    object: (member_expression property: (property_identifier) @owner)
    property: (property_identifier) @_method)
  arguments: (arguments (string (string_fragment) @name))
  (#eq? @owner "classList")
  (#any-of? @_method "add" "remove" "toggle" "contains" "replace")) @reference.read
(call_expression
  function: (member_expression property: (property_identifier) @owner)
  arguments: (arguments . (string (string_fragment) @name))
  (#any-of? @owner "querySelector" "querySelectorAll" "closest" "matches")) @reference.read
