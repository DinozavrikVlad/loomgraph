; A function of the file, `local` or global; a function of a table,
; `function M.run()` or `M.run = function() end`; a method, `function
; Helper:help()`. A `local` one is seen only in its file. Each table a
; function belongs to becomes a type of the file, after the query.
(function_declaration "local" @local name: (identifier) @name) @definition.function
(function_declaration name: (identifier) @name) @definition.function
(variable_declaration
  "local" @local
  (assignment_statement
    (variable_list . name: (identifier) @name .)
    (expression_list . value: (function_definition) .))) @definition.function
(chunk
  (assignment_statement
    (variable_list . name: (identifier) @name .)
    (expression_list . value: (function_definition) .)) @definition.function)
(function_declaration
  name: (dot_index_expression
    table: (identifier) @owner
    field: (identifier) @name)) @definition.function
(function_declaration
  name: (method_index_expression
    table: (identifier) @owner
    method: (identifier) @name)) @definition.method
(assignment_statement
  (variable_list
    .
    name: (dot_index_expression table: (identifier) @owner field: (identifier) @name)
    .)
  (expression_list . value: (function_definition) .)) @definition.function

(function_call name: (identifier) @name) @reference.call
(function_call
  name: [
    (dot_index_expression table: (identifier) @owner field: (identifier) @name)
    (method_index_expression table: (identifier) @owner method: (identifier) @name)
  ]) @reference.call
(function_call
  name: [
    (dot_index_expression table: (_) @receiver field: (identifier) @name)
    (method_index_expression table: (_) @receiver method: (identifier) @name)
  ]) @reference.call
