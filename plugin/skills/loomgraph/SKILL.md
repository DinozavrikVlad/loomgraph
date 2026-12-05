---
name: loomgraph
description: Ask the project's code graph before searching or reading files. It knows every function, method, type, constant, file and document heading with its file and line, and the calls, imports, inheritance and links between them.
when_to_use: Use when you need to find where something is defined, what calls it or what it calls, what a file or module holds, how two parts of the code connect, which documents mention a piece of code, or what a change would touch. Works in any git repository; the graph builds itself.
allowed-tools:
  - Bash(loomgraph query *)
  - Bash(loomgraph explain *)
  - Bash(loomgraph path *)
---

# Ask the code graph

`loomgraph` reads the project with tree-sitter and keeps a graph of it in
`loomgraph-out/graph.json`. Each command below builds the graph first when it
is missing or older than the files, so there is nothing to set up.

| Command | Use it for |
| --- | --- |
| `loomgraph query "<question>"` | A question in words: "what calls save", "how is the config loaded". The matching nodes with file and line, and the edges around them. |
| `loomgraph explain <name>` | One node: where it is defined, what it calls, what calls it, what imports or links to it. |
| `loomgraph path <a> <b>` | The shortest chain of calls, imports and links from one node to another. |

- Spell names as the code does: `Store::save`, `save`, `tax.Rate`, or a
  file's path such as `src/store.rs`.
- A name that fits several nodes exits with status 3 and lists them; ask
  again with one of their ids. `path` with both names on one node exits
  with 3 too. A name that fits none exits with 4 and lists close names, if
  there are any; a question that matches nothing exits with 4 too. Two nodes
  with no path between them exit with 5. Both still say so on stdout.
- Each call, read and inheritance says what it rests on, `via`, most
  certain first: `type`, `path`, `import`, then the one definition by that
  name in the same `file`, an `imported-file`, the `folder` or the whole
  `tree`. Check the last four in the file.
- `--json` prints the whole answer, with no budget, for when the text is cut.
- Read files after the graph has pointed at them, for the lines you will
  change. A subagent that searches the code can be told to start the same
  way.
