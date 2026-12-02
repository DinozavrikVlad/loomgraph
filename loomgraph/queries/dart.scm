(class_declaration name: (identifier) @name) @definition.type
(mixin_declaration name: (identifier) @name) @definition.type
(extension_declaration name: (identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.type
(type_alias (type_identifier) @name) @definition.type

(function_declaration signature: (function_signature name: (identifier) @name)) @definition.function
(getter_declaration signature: (getter_signature name: (identifier) @name)) @definition.function
(method_declaration signature: (method_signature (function_signature name: (identifier) @name))) @definition.function
(method_declaration signature: (method_signature (getter_signature name: (identifier) @name))) @definition.function
(method_declaration signature: (method_signature (setter_signature name: (identifier) @name))) @definition.function
(member_declaration (declaration (function_signature name: (identifier) @name))) @definition.function
(top_level_variable_declaration
  (static_final_declaration_list (static_final_declaration name: (identifier) @name) @definition.constant))

(class_declaration
  name: (identifier) @owner
  superclass: (superclass type: (type . (type_identifier) @name) @relation.inherits))
(class_declaration
  name: (identifier) @owner
  superclass: (superclass (mixins (type . (type_identifier) @name) @relation.inherits)))
(class_declaration
  name: (identifier) @owner
  interfaces: (interfaces (type . (type_identifier) @name) @relation.implements))
(mixin_declaration
  name: (identifier) @owner
  interfaces: (interfaces (type . (type_identifier) @name) @relation.implements))

(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (member_expression object: (identifier) @owner property: (identifier) @name)) @reference.call
(call_expression
  function: (member_expression object: (_) @receiver property: (identifier) @name)) @reference.call
(call_expression
  function: (null_aware_member_expression object: (_) @receiver property: (identifier) @name)) @reference.call
(new_expression type: (type . (type_identifier) @name)) @reference.call
(const_object_expression type: (type . (type_identifier) @name)) @reference.call
(constructor_invocation type: (type_identifier) @name) @reference.call

(import_specification uri: (configurable_uri (uri (string_literal) @path))) @import
(import_specification uri: (uri (string_literal) @path)) @import
(import_specification uri: (configurable_uri (uri (string_literal) @path)) alias: (identifier) @alias) @import
(import_specification uri: (uri (string_literal) @path) alias: (identifier) @alias) @import
(library_export uri: (configurable_uri (uri (string_literal) @path))) @import
(part_directive uri: (uri (string_literal) @path)) @import.mod
