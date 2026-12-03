; A method with a body: one an interface only declares would make every
; call by that name ambiguous.
(class_declaration name: (name) @name) @definition.type
(trait_declaration name: (name) @name) @definition.type
(enum_declaration name: (name) @name) @definition.type
(interface_declaration name: (name) @name) @definition.interface
(method_declaration name: (name) @name body: (_)) @definition.function
(function_definition name: (name) @name) @definition.function
(const_declaration (const_element (name) @name) @definition.constant)

(class_declaration name: (name) @owner (base_clause [
  (name) @name
  (qualified_name (name) @name .)
] @relation.inherits))
(class_declaration name: (name) @owner (class_interface_clause [
  (name) @name
  (qualified_name (name) @name .)
] @relation.implements))
(interface_declaration name: (name) @owner (base_clause [
  (name) @name
  (qualified_name (name) @name .)
] @relation.inherits))

(function_call_expression function: [
  (name) @name
  (qualified_name (name) @name .)
]) @reference.call
(member_call_expression
  object: (variable_name (name) @owner)
  name: (name) @name
  (#eq? @owner "this")) @reference.call
(member_call_expression object: (_) @receiver name: (name) @name) @reference.call
(nullsafe_member_call_expression object: (_) @receiver name: (name) @name) @reference.call
(scoped_call_expression scope: [
  (name) @owner
  (qualified_name (name) @owner .)
  (relative_scope) @owner
] name: (name) @name) @reference.call
(object_creation_expression [
  (name) @name
  (qualified_name (name) @name .)
]) @reference.call

; `Limits::MAX`, `self::MAX`.
(class_constant_access_expression
  [(name) (relative_scope)] @owner
  (name) @name .) @reference.read

; `use App\Util\Strings;` a class, `use function App\Util\trim_all;` a
; function; `require __DIR__ . '/helpers.php'` a file.
(namespace_use_clause (qualified_name) @path) @import
(namespace_use_clause
  type: "function"
  (qualified_name (name) @alias @item) @path) @import
[
  (require_expression [
    (string (string_content) @path)
    (binary_expression right: (string (string_content) @path))
  ])
  (require_once_expression [
    (string (string_content) @path)
    (binary_expression right: (string (string_content) @path))
  ])
  (include_expression [
    (string (string_content) @path)
    (binary_expression right: (string (string_content) @path))
  ])
  (include_once_expression [
    (string (string_content) @path)
    (binary_expression right: (string (string_content) @path))
  ])
] @import
