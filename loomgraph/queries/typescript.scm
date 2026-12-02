(abstract_class_declaration name: (type_identifier) @name) @definition.type
(interface_declaration name: (type_identifier) @name) @definition.interface
(type_alias_declaration name: (type_identifier) @name) @definition.type
(enum_declaration name: (identifier) @name) @definition.type
(function_signature name: (identifier) @name) @definition.function
(method_signature name: (property_identifier) @name) @definition.method
(abstract_method_signature name: (property_identifier) @name) @definition.method

(class_declaration
  name: (type_identifier) @owner
  (class_heritage (implements_clause (type_identifier) @name))) @relation.implements
(class_declaration
  name: (type_identifier) @owner
  (class_heritage (extends_clause value: (identifier) @name))) @relation.inherits
(interface_declaration
  name: (type_identifier) @owner
  (extends_type_clause type: (type_identifier) @name)) @relation.inherits
