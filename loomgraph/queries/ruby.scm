; A module is a type too: it holds methods, and `include` mixes them in.
(class name: [(constant) @name (scope_resolution name: (constant) @name)]) @definition.type
(module name: [(constant) @name (scope_resolution name: (constant) @name)]) @definition.type
(method name: (_) @name) @definition.function
(singleton_method name: (_) @name) @definition.function
(assignment left: (constant) @name) @definition.constant

(class
  name: [(constant) @owner (scope_resolution name: (constant) @owner)]
  superclass: (superclass [
    (constant) @name
    (scope_resolution name: (constant) @name)
  ]) @relation.inherits)
; `include`, `extend` and `prepend` bring a module's methods in, as a
; superclass does.
(_
  name: [(constant) @owner (scope_resolution name: (constant) @owner)]
  body: (body_statement
    (call
      method: (identifier) @_mixin
      arguments: (argument_list [
        (constant) @name
        (scope_resolution name: (constant) @name)
      ])) @relation.inherits)
  (#any-of? @_mixin "include" "extend" "prepend"))

(call !receiver method: (identifier) @name) @reference.call
(call receiver: (self) @owner method: (identifier) @name) @reference.call
(call
  receiver: [(constant) @owner (scope_resolution name: (constant) @owner)]
  method: (identifier) @name
  (#not-eq? @name "new")) @reference.call
; `Helper.new` builds a `Helper`.
(call
  receiver: [(constant) @name (scope_resolution name: (constant) @name)]
  method: (identifier) @_new
  (#eq? @_new "new")) @reference.call
(call
  receiver: (_) @receiver
  method: (identifier) @name
  (#not-eq? @name "new")) @reference.call

; `Limits::MAX`.
(scope_resolution
  scope: [(constant) @owner (scope_resolution name: (constant) @owner)]
  name: (constant) @name) @reference.read

; `require_relative "util/strings"`, `require "app/runner"`.
(call
  !receiver
  method: (identifier) @_require
  arguments: (argument_list . (string (string_content) @path))
  (#any-of? @_require "require" "require_relative")) @import
