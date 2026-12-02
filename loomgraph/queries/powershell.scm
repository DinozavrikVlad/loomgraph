(function_statement (function_name) @name) @definition.function
(class_statement . (simple_name) @name) @definition.type
(class_method_definition (simple_name) @name) @definition.function

(command command_name: (command_name) @name) @reference.call

(command
  (command_invokation_operator) @_op
  command_name: (_) @path
  (#eq? @_op ".")) @import
(command
  command_name: (_) @path
  (#match? @path "\\.ps1[\"']?$")) @import.run
