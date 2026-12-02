(function_definition name: (word) @name) @definition.function

(command name: (command_name (word) @name)) @reference.call

(command
  name: (command_name (word) @_cmd)
  .
  argument: (_) @path
  (#any-of? @_cmd "source" ".")) @import

(command
  name: (command_name (_) @path)
  (#match? @path "\\.(sh|bash)[\"']?$")) @import.run

(command
  name: (command_name (word) @_cmd)
  argument: (_) @path
  (#any-of? @_cmd "bash" "sh" "zsh" "dash" "exec")
  (#match? @path "\\.(sh|bash)[\"']?$")) @import.run
