; A method with a body (a block or `=>`): one an interface only declares
; would make every call by that name ambiguous. A constant is a `const`
; field.
(class_declaration name: (identifier) @name) @definition.type
(struct_declaration name: (identifier) @name) @definition.type
(record_declaration name: (identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.type
(interface_declaration name: (identifier) @name) @definition.interface
(method_declaration name: (identifier) @name body: (_)) @definition.function
(method_declaration name: (identifier) @name (arrow_expression_clause)) @definition.function
(field_declaration
  (modifier) @_const
  (variable_declaration (variable_declarator name: (identifier) @name))
  (#eq? @_const "const")) @definition.constant

; The base list doesn't say which name is the class: by the convention of
; C#, `IName` is an interface.
(_
  name: (identifier) @owner
  (base_list [
    (identifier) @name
    (generic_name (identifier) @name)
    (qualified_name name: (identifier) @name)
  ] @relation.inherits)
  (#not-match? @name "^I[A-Z]"))
(_
  name: (identifier) @owner
  (base_list [
    (identifier) @name
    (generic_name (identifier) @name)
    (qualified_name name: (identifier) @name)
  ] @relation.implements)
  (#match? @name "^I[A-Z]"))

(invocation_expression function: (identifier) @name) @reference.call
(invocation_expression function: (generic_name (identifier) @name)) @reference.call
(invocation_expression
  function: (member_access_expression expression: "this" @owner name: (identifier) @name)) @reference.call
(invocation_expression
  function: (member_access_expression expression: (identifier) @owner name: (identifier) @name)) @reference.call
(invocation_expression
  function: (member_access_expression expression: _ @receiver name: (identifier) @name)) @reference.call
(object_creation_expression type: [
  (identifier) @name
  (generic_name (identifier) @name)
  (qualified_name name: (identifier) @name)
]) @reference.call

; `Limits.Max`: a read through a type, linked only to a constant.
(member_access_expression
  expression: (identifier) @owner
  name: (identifier) @name) @reference.read

(namespace_declaration name: (_) @name) @namespace
(file_scoped_namespace_declaration name: (_) @name) @namespace

; `using App.Util;` a namespace; `using Json = System.Text.Json;` binds a
; name to one; `using static App.Util.Strings;` a type.
(using_directive !name . [(identifier) (qualified_name)] @path) @import
(using_directive name: (identifier) @alias [(identifier) (qualified_name)] @path) @import
