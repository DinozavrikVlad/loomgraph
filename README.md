**English** | [Русский](README.ru.md)

# loomgraph

[![CI](https://github.com/profax/loomgraph/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/profax/loomgraph/actions/workflows/ci.yml)

A graph of a codebase and its documents that an agent can ask instead of
reading files: what calls this, how these two parts connect, what this
module is for. The same files always give the same graph.

> Early: `build` and `query` work for Rust, Go, TypeScript, JavaScript and
> Python. The first release is in progress; the rest of the plan is below.

## How it works

- **Nodes come from parsing only.** Code is read with tree-sitter grammars;
  documents give nodes from their headings, links and the code names they
  mention. No model decides which nodes exist, so the graph changes only
  when the files do, and it shrinks only when a file is deleted.
- **A model adds meaning on top.** An LLM may suggest links between nodes
  that already exist. Each answer is checked (the schema, and that both ends
  exist) and stored under the hash of the document it came from: an
  unchanged document keeps its links, and a wrong answer is dropped and
  asked again on the next run. `loomgraph status` will show how many
  documents still have no such links.

## Commands

| Command | What it answers | |
| --- | --- | --- |
| `loomgraph build [folder]` | Builds the graph of a folder, in `loomgraph-out/graph.json` | Works |
| `loomgraph query "<question>"` | The nodes and links that answer a question | Works |
| `loomgraph path <a> <b>` | How two nodes connect | Planned |
| `loomgraph explain <node>` | A node, its neighbours and where it is defined | Planned |
| `loomgraph status` | What the graph holds and what is still missing | Planned |

`build` reads the files git would track, so `.gitignore` applies. Every file
is a node; code also gives its functions, methods, types and constants, and
links for what contains, calls, imports, implements and extends what. A call
is linked only when exactly one definition fits it, so a link in the graph
is never a guess.

`query` scores nodes by the words of the question found in their names, then
walks two steps from the best ones. Name things as the code spells them:
`SellerClient`, `company_requisites`. The answer is cut to about 2000 tokens
(`--budget`); `--json` gives all of it.

The graph is built the same way on every run: the same files give the same
bytes in `graph.json`.

## Languages

Rust, Go, TypeScript and TSX, JavaScript and JSX, Python. Each comes with a
sample project and the graph it must give, in `loomgraph/tests/samples/`.
The goal is every language [Graphify](https://github.com/Graphify-Labs/graphify)
reads. A language is a tree-sitter grammar and a query; see
`loomgraph/queries/README.md`.

## Credits

loomgraph follows the design of Graphify by Safi Shamsi and the Graphify
contributors. Code carried over from it keeps its notice; see `NOTICE`.

## License

[Apache-2.0](LICENSE).
