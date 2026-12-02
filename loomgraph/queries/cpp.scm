(function_definition
  declarator: (function_declarator declarator: (field_identifier) @name)) @definition.function
(function_definition
  declarator: (function_declarator
    declarator: (qualified_identifier scope: (_) @owner name: (identifier) @name))) @definition.method
(class_specifier name: (type_identifier) @name body: (_)) @definition.type
(namespace_definition name: (namespace_identifier) @name) @definition.module

(class_specifier
  name: (type_identifier) @owner
  (base_class_clause (type_identifier) @name @relation.inherits))
(class_specifier
  name: (type_identifier) @owner
  (base_class_clause
    (qualified_identifier name: (type_identifier) @name) @relation.inherits))
(struct_specifier
  name: (type_identifier) @owner
  (base_class_clause (type_identifier) @name @relation.inherits))
(struct_specifier
  name: (type_identifier) @owner
  (base_class_clause
    (qualified_identifier name: (type_identifier) @name) @relation.inherits))

(call_expression
  function: (qualified_identifier scope: (_) @qualifier name: (identifier) @name)) @reference.call
(call_expression
  function: (field_expression argument: (this) @owner field: (field_identifier) @name)) @reference.call
(call_expression
  function: (field_expression argument: (_) @receiver field: (field_identifier) @name)) @reference.call
(new_expression type: (type_identifier) @name) @reference.call
