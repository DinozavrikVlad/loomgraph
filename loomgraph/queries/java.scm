; A method with a body: an abstract one or one an interface only declares
; would make every call by that name ambiguous.
(class_declaration name: (identifier) @name) @definition.type
(record_declaration name: (identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.type
(interface_declaration name: (identifier) @name) @definition.interface
(annotation_type_declaration name: (identifier) @name) @definition.interface
(method_declaration name: (identifier) @name body: (block)) @definition.function
; A constant is a field written in capitals.
(field_declaration
  declarator: (variable_declarator
    name: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$"))) @definition.constant

(class_declaration
  name: (identifier) @owner
  superclass: (superclass [
    (type_identifier) @name
    (generic_type (type_identifier) @name)
  ]) @relation.inherits)
(class_declaration
  name: (identifier) @owner
  interfaces: (super_interfaces (type_list [
    (type_identifier) @name
    (generic_type (type_identifier) @name)
  ] @relation.implements)))
(record_declaration
  name: (identifier) @owner
  interfaces: (super_interfaces (type_list [
    (type_identifier) @name
    (generic_type (type_identifier) @name)
  ] @relation.implements)))
(enum_declaration
  name: (identifier) @owner
  interfaces: (super_interfaces (type_list [
    (type_identifier) @name
    (generic_type (type_identifier) @name)
  ] @relation.implements)))
(interface_declaration
  name: (identifier) @owner
  (extends_interfaces (type_list [
    (type_identifier) @name
    (generic_type (type_identifier) @name)
  ] @relation.inherits)))

(method_invocation !object name: (identifier) @name) @reference.call
(method_invocation object: (this) @owner name: (identifier) @name) @reference.call
(method_invocation object: (identifier) @owner name: (identifier) @name) @reference.call
(method_invocation object: (_) @receiver name: (identifier) @name) @reference.call
(object_creation_expression type: [
  (type_identifier) @name
  (generic_type (type_identifier) @name)
]) @reference.call

; `Limits.MAX`: a constant read through its class.
(field_access
  object: (identifier) @owner
  field: (identifier) @name (#match? @name "^[A-Z][A-Z0-9_]+$")) @reference.read

; `import a.b.Strings;` imports a class; `import static a.b.Strings.trim;`
; takes `trim` from it; `import a.b.*;` a whole package, `@alias` `*`.
(import_declaration (scoped_identifier) @path) @import
(import_declaration (scoped_identifier) @path (asterisk) @alias) @import
(import_declaration
  "static"
  (scoped_identifier scope: (_) @path name: (identifier) @alias @item)) @import
