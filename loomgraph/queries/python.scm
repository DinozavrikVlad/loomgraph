(function_definition name: (identifier) @name) @definition.function
(class_definition name: (identifier) @name) @definition.type

(class_definition
  name: (identifier) @owner
  superclasses: (argument_list (identifier) @name)) @relation.inherits
(class_definition
  name: (identifier) @owner
  superclasses: (argument_list (attribute attribute: (identifier) @name))) @relation.inherits

(call function: (identifier) @name) @reference.call
(call function: (attribute object: (identifier) @owner attribute: (identifier) @name)) @reference.call
(call function: (attribute object: (_) @receiver attribute: (identifier) @name)) @reference.call

(import_statement name: (dotted_name) @path) @import
(import_statement name: (aliased_import name: (dotted_name) @path alias: (identifier) @alias)) @import
(import_from_statement module_name: (_) @path name: (dotted_name) @item @alias) @import
(import_from_statement
  module_name: (_) @path
  name: (aliased_import name: (dotted_name) @item alias: (identifier) @alias)) @import
(import_from_statement module_name: (_) @path (wildcard_import)) @import

; A constant is a module-level or class-level name written in capitals, and
; read by that name: `Kind.ADMIN`, `self.ADMIN`, `cls.ADMIN` in the class.
(module
  (expression_statement
    (assignment left: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @definition.constant))
(class_definition
  body: (block
    (expression_statement
      (assignment left: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @definition.constant)))
((identifier) @name @reference.read (#match? @name "^[A-Z][A-Z0-9_]+$"))
(attribute
  object: (identifier) @owner
  attribute: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @reference.read
