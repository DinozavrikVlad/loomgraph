(function_declaration name: (identifier) @name) @definition.function
(method_declaration
  receiver: (parameter_list
    (parameter_declaration
      type: [
        (type_identifier) @owner
        (pointer_type (type_identifier) @owner)
        (generic_type type: (type_identifier) @owner)
        (pointer_type (generic_type type: (type_identifier) @owner))
      ]))
  name: (field_identifier) @name) @definition.method
(type_spec name: (type_identifier) @name type: (interface_type)) @definition.interface
(type_spec name: (type_identifier) @name) @definition.type
(type_alias name: (type_identifier) @name) @definition.type
(source_file (const_declaration (const_spec name: (identifier) @name) @definition.constant))
(source_file (var_declaration (var_spec name: (identifier) @name) @definition.constant))

(call_expression function: (identifier) @name) @reference.call
(call_expression
  function: (selector_expression operand: (identifier) @owner field: (field_identifier) @name)) @reference.call
(call_expression
  function: (selector_expression operand: (_) @receiver field: (field_identifier) @name)) @reference.call
(composite_literal type: (type_identifier) @name) @reference.call
(selector_expression operand: (identifier) @owner field: (field_identifier) @name) @reference.read
(composite_literal
  type: (qualified_type package: (package_identifier) @owner name: (type_identifier) @name)) @reference.call

(import_spec name: (package_identifier) @alias path: (interpreted_string_literal) @path) @import
(import_spec path: (interpreted_string_literal) @path) @import
