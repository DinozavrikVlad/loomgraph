(class_declaration name: (type_identifier) @name) @definition.type
(class_declaration name: (user_type (type_identifier) @name)) @scope
(protocol_declaration name: (type_identifier) @name) @definition.interface
(function_declaration name: (simple_identifier) @name) @definition.function

(class_declaration
  name: (type_identifier) @owner
  (inheritance_specifier inherits_from: (user_type (type_identifier) @name)) @relation.inherits)

(call_expression . (simple_identifier) @name) @reference.call
(call_expression
  . (navigation_expression
    target: (self_expression) @owner
    suffix: (navigation_suffix suffix: (simple_identifier) @name))) @reference.call
(call_expression
  . (navigation_expression
    target: (simple_identifier) @owner
    suffix: (navigation_suffix suffix: (simple_identifier) @name))) @reference.call
(call_expression
  . (navigation_expression
    target: (_) @receiver
    suffix: (navigation_suffix suffix: (simple_identifier) @name))) @reference.call

; `@Option(help: …) var x` and `Box<Int>(1)` construct the type.
(attribute (user_type (type_identifier) @name .) "(") @reference.call
(constructor_expression
  constructed_type: (user_type (type_identifier) @name .)) @reference.call
(constructor_expression
  constructed_type: (user_type (type_identifier) @name . (type_arguments) .)) @reference.call

(import_declaration (identifier) @path) @import
