; A name bound to a function, in a let or an attribute set, is a function;
; any other name a let binds is a constant.
(binding_set
  (binding
    attrpath: (attrpath . (identifier) @name .)
    expression: (function_expression)) @definition.function)
(let_expression
  (binding_set
    (binding attrpath: (attrpath . (identifier) @name .)) @definition.constant))

; A systemd unit: `systemd.services.name`, `systemd.user.timers.name`, and
; the same with the units in an attribute set. `@owner` carries the kind of
; unit; the program names the node `name.service`, as systemd does.
(binding
  attrpath: (attrpath
    . (identifier) @_systemd
    . (identifier) @owner
    . [(identifier) (string_expression)] @name .)
  (#eq? @_systemd "systemd")
  (#any-of? @owner "services" "timers" "sockets" "paths")) @definition.script
(binding
  attrpath: (attrpath
    . (identifier) @_systemd
    . (identifier) @_user
    . (identifier) @owner
    . [(identifier) (string_expression)] @name .)
  (#eq? @_systemd "systemd")
  (#eq? @_user "user")
  (#any-of? @owner "services" "timers" "sockets" "paths")) @definition.script
(binding
  attrpath: (attrpath
    . (identifier) @_systemd
    . (identifier) @owner .)
  expression: (attrset_expression
    (binding_set
      (binding attrpath: (attrpath . [(identifier) (string_expression)] @name .)) @definition.script))
  (#eq? @_systemd "systemd")
  (#any-of? @owner "services" "timers" "sockets" "paths"))
(binding
  attrpath: (attrpath
    . (identifier) @_systemd
    . (identifier) @_user
    . (identifier) @owner .)
  expression: (attrset_expression
    (binding_set
      (binding attrpath: (attrpath . [(identifier) (string_expression)] @name .)) @definition.script))
  (#eq? @_systemd "systemd")
  (#eq? @_user "user")
  (#any-of? @owner "services" "timers" "sockets" "paths"))

(apply_expression function: (variable_expression name: (identifier) @name)) @reference.call
(apply_expression
  function: (select_expression
    expression: (variable_expression name: (identifier) @owner)
    attrpath: (attrpath . (identifier) @name .))) @reference.call
(variable_expression name: (identifier) @name) @reference.read

; A module's `imports`, the `modules` of a flake's system, and `import
; ./x.nix` or `callPackage ./x { }` anywhere. Bound to a name, the import is
; that name's module; `inherit (import ./x.nix) a b;` takes `a` and `b` from
; it.
(binding
  attrpath: (attrpath (identifier) @_imports .)
  expression: (list_expression (path_expression) @path)
  (#any-of? @_imports "imports" "modules")) @import
(apply_expression
  function: [
    (variable_expression name: (identifier) @_fn)
    (select_expression attrpath: (attrpath (identifier) @_fn .))
  ]
  argument: (path_expression) @path
  (#any-of? @_fn "import" "callPackage")) @import
(binding
  attrpath: (attrpath . (identifier) @alias .)
  expression: (apply_expression
    function: (variable_expression name: (identifier) @_fn)
    argument: (path_expression) @path)
  (#eq? @_fn "import")) @import
(binding
  attrpath: (attrpath . (identifier) @alias .)
  expression: (apply_expression
    function: (apply_expression
      function: (variable_expression name: (identifier) @_fn)
      argument: (path_expression) @path))
  (#eq? @_fn "import")) @import
(inherit_from
  expression: (apply_expression
    function: (variable_expression name: (identifier) @_fn)
    argument: (path_expression) @path)
  attrs: (inherited_attrs (identifier) @alias @item)
  (#eq? @_fn "import")) @import
(inherit_from
  expression: (apply_expression
    function: (apply_expression
      function: (variable_expression name: (identifier) @_fn)
      argument: (path_expression) @path))
  attrs: (inherited_attrs (identifier) @alias @item)
  (#eq? @_fn "import")) @import

; Any other path to a script is a file the module runs or installs:
; `builtins.readFile ./token-eject.sh`, `"${./backup.py}"`.
((path_expression) @path @import.run
  (#match? @path "\\.(sh|bash|py|ps1|js|mjs|ts)$"))
