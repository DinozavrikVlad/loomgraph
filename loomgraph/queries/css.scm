; A class each selector names, and each custom property a declaration sets.
; The program puts the dot before a class: `.card`.
(class_selector (class_name) @name) @definition.class
((declaration (property_name) @name) @definition.constant
  (#match? @name "^--"))

((call_expression
  (function_name) @_var
  (arguments . (_) @name)) @reference.read
  (#eq? @_var "var")
  (#match? @name "^--"))

(import_statement (string_value) @path) @import
