(class_declaration name: (identifier) @name) @definition.type
(object_declaration name: (identifier) @name) @definition.type
(function_declaration name: (identifier) @name) @definition.function
(source_file (property_declaration (variable_declaration (identifier) @name)) @definition.constant)

(class_declaration
  name: (identifier) @owner
  (delegation_specifiers
    (delegation_specifier
      (constructor_invocation (user_type . (identifier) @name))) @relation.inherits))
(class_declaration
  name: (identifier) @owner
  (delegation_specifiers
    (delegation_specifier (user_type . (identifier) @name)) @relation.implements))
(object_declaration
  name: (identifier) @owner
  (delegation_specifiers
    (delegation_specifier
      (constructor_invocation (user_type . (identifier) @name))) @relation.inherits))

(call_expression . (identifier) @name) @reference.call
(call_expression
  . (navigation_expression . (this_expression) @owner . (identifier) @name)) @reference.call
(call_expression
  . (navigation_expression . (identifier) @owner . (identifier) @name)) @reference.call
(call_expression
  . (navigation_expression . (_) @receiver . (identifier) @name)) @reference.call

(import (qualified_identifier) @path) @import
