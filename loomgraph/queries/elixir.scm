; Everything is a call: `defmodule App.Runner do … end` is a module named
; as written, `def run(x)` a function of the module around it. A `defp` is
; private. The clauses of one function become one node after the query.
(call
  target: (identifier) @_kw (#eq? @_kw "defmodule")
  (arguments . (alias) @name)) @definition.module
(call
  target: (identifier) @_kw (#eq? @_kw "defprotocol")
  (arguments . (alias) @name)) @definition.interface
(call
  target: (identifier) @_kw
  (#any-of? @_kw "def" "defmacro" "defguard" "defdelegate")
  (arguments
    .
    [
      (call target: (identifier) @name)
      (identifier) @name
      (binary_operator left: (call target: (identifier) @name) operator: "when")
    ])) @definition.function
(call
  target: (identifier) @local
  (#any-of? @local "defp" "defmacrop" "defguardp")
  (arguments
    .
    [
      (call target: (identifier) @name)
      (identifier) @name
      (binary_operator left: (call target: (identifier) @name) operator: "when")
    ])) @definition.function

; `defimpl App.Proto, for: App.Runner`: the module implements the
; protocol; `@behaviour GenServer` in a module, the behaviour.
(call
  target: (identifier) @_kw (#eq? @_kw "defimpl")
  (arguments
    .
    (alias) @name
    (keywords
      (pair
        key: (keyword) @_for (#eq? @_for "for: ")
        value: (alias) @owner)))) @relation.implements
(call
  target: (identifier) @_kw (#eq? @_kw "defmodule")
  (arguments . (alias) @owner)
  (do_block
    (unary_operator
      operator: "@"
      operand: (call
        target: (identifier) @_b (#eq? @_b "behaviour")
        (arguments . (alias) @name))) @relation.implements))

(call target: (identifier) @name) @reference.call
(call
  target: (dot
    left: (alias) @qualifier
    right: (identifier) @name)) @reference.call
(call
  target: (dot
    left: (identifier) @owner
    right: (identifier) @name)) @reference.call
; `&step/1`, `&Strings.trim/1`: a function passed on.
(unary_operator
  operator: "&"
  operand: (binary_operator
    left: (identifier) @name
    operator: "/")) @reference.call
(unary_operator
  operator: "&"
  operand: (binary_operator
    left: (call
      target: (dot
        left: (alias) @qualifier
        right: (identifier) @name))
    operator: "/")) @reference.call
