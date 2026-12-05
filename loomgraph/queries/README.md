# Queries

A tree-sitter query for each language says what the graph takes from a
file. Some are put together from shared files (`Lang::source` in
`src/lang.rs`): TypeScript is `ecma.scm` and `typescript.scm`, TSX adds
`jsx.scm`, JavaScript is `ecma.scm`, `javascript.scm` and `jsx.scm`, C++ and
Objective-C are `c.scm` and their own. A change to a shared file changes
every language that takes it. Astro takes TSX's query: `src/astro.rs` makes
a component into TSX first. The program reads only these capture names:

| Capture | On | Means |
| --- | --- | --- |
| `@definition.<kind>` | the defining node | A node of kind `function`, `method`, `type`, `interface`, `module`, `macro`, `constant`, `resource` (a Terraform resource, data source or provider), `class` (a CSS class) or `script` (a script of `package.json`, a job of a workflow, a systemd unit of a Nix module), named by `@name` |
| `@scope` | a block | Definitions inside belong to `@name`, which is not defined here (a Rust `impl`) |
| `@owner` | a name | With a definition, the type it belongs to (a Go receiver). With a call, the qualifier before the name (`store` in `store.save()`) |
| `@local` | a keyword | With a definition, it is seen only in its own file (a Lua `local function`) |
| `@qualifier` | a path | With a call, the whole path before the name, read like a `use` (`shop_tax` in `shop_tax::rate()`); also gives `@owner`, its last segment. Rust, C++ and Elixir; a call with a path never goes through a value |
| `@reference.call` | a call | A call of `@name` |
| `@reference.read` | a name | A read of the constant `@name`, qualified by `@owner` or `@qualifier`. A bare name links only to a constant the file imports by name or, except in Go, to one in the file; in Rust also to one in what the file imports whole. In TypeScript and JavaScript the query reads names in capitals only: the program reads the others (`src/ecma.rs`), in a file that declares the name once. In SQL it reads a table or a view, found like a call. A CSS class or custom property (`.card`, `--gap`) is found like a call too; a class named in markup or a script comes as `@name` with `@owner` saying where (`class`, `classList`, `querySelector`) |
| `@relation.implements`, `@relation.inherits` | a declaration | `@owner` implements or extends `@name` |
| `@import` | an import | Imports `@path`. `@alias` alone binds a name to the imported module itself; with `@item`, the alias names the item `@item` taken from it |
| `@namespace` | a declaration | The file's code is in the namespace `@name` (C#): a `using` of it imports the files that declare it |
| `@import.mod` | a declaration | A Rust `mod name;` or a Dart `part` that pulls in another file |
| `@import.run` | a command | A shell or PowerShell script or a workflow step that runs the script at `@path`, or a Nix path to a script: a `runs` edge, and none of its functions become callable |

When several patterns match the same node, the one with more captures wins,
then the one written first; a node captured both as a function and as a
constant is a function. A function whose owner is a type, an interface or
a scope becomes a method. Captures that start with `_` are for predicates only.

A call that captures `@receiver` was made through a value (`x.save()`), so
it resolves only to a method; one without it never resolves to a method.
In every language with typed values (the list is at the top of
`src/receiver/mod.rs`) the program reads the value's type from the tree
itself; the query only marks the call with `@receiver`. Lua declares no
types: the program reads the `require`s, the table a file returns and the
tables its functions belong to (`src/lua.rs`). In Elixir it reads `alias`,
`import`, `require` and `use` and makes one node of a function's clauses
(`src/elixir.rs`). In Zig it reads the `@import`s, the fields of containers
and which functions are not `pub` (`src/zig.rs`), and in Rust the functions
a `macro_rules!` macro writes (`src/rust_macros.rs`). Terraform's query is
empty: a block's name is joined from its labels (`aws_instance.web`), so
`src/hcl.rs` reads the whole file.
