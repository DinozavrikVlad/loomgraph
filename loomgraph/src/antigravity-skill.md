---
name: loomgraph
description: Ask the project's code graph before searching or reading files. It knows every function, method, type, constant, file and document heading with its file and line, and the calls, imports, inheritance and links between them.
when_to_use: Use when you need to find where something is defined, what calls it or what it calls, what a file or module holds, how two parts of the code connect, which documents mention a piece of code, or what a change would touch. Works in any git repository; the graph builds itself.
---

# Ask the code graph

The `loomgraph` MCP server reads the project with tree-sitter and keeps a
graph of it in `loomgraph-out/graph.json`. Each tool below builds the graph
first when it is missing or older than the files, so there is nothing to set
up.

| Tool | Use it for |
| --- | --- |
| `query` | A question in words: "what calls save", "how is the config loaded". The matching nodes with file and line, and the edges around them. |
| `explain` | One node: where it is defined, what it calls, what calls it, what imports or links to it. |
| `path` | The shortest chain of calls, imports and links from one node to another. |

- Spell names as the code does: `Store::save`, `save`, `tax.Rate`, or a
  file's path such as `src/store.rs`.
- A name that fits several nodes is an error that lists them; ask again
  with one of their ids. A name that fits none is an error that lists close
  names, if there are any; so does `path` with both names on one node.
- Each call, read and inheritance says what it rests on, `via`, most
  certain first: `type`, `path`, `import`, then the one definition by that
  name in the same `file`, an `imported-file`, the `folder` or the whole
  `tree`. Check the last four in the file.
- A larger `budget` shows more when the answer is cut.
- Read files after the graph has pointed at them, for the lines you will
  change.
