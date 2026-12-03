# Changelog

Notable changes, newest first.

## Unreleased

- `loomgraph build`: the graph of a folder from tree-sitter parsing, for
  the languages the README lists, and of Markdown documents:
  their headings (a front matter `title` when there is no `#` heading),
  their links and the files and definitions their code
  spans name.
- `loomgraph query`: the part of the graph that answers a question.
- `loomgraph explain`: a node and every edge it has, grouped by kind.
- Each call, read and inheritance says what it rests on, `via`, from the
  value's type down to the one definition by that name in the tree.
- `loomgraph path`: the shortest chain of edges between two nodes.
- The repository: license, checks and CI.
- `accuracy/`: the graph's calls measured against a compiler's SCIP index,
  with floors CI holds.
