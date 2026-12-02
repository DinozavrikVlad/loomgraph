**English** | [Русский](README.ru.md)

# loomgraph

[![CI](https://github.com/profax/loomgraph/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/profax/loomgraph/actions/workflows/ci.yml)

A graph of a codebase and its documents that an agent can ask instead of
reading files: what calls this, how these two parts connect, what this
module is for. The same files always give the same graph.

> Not usable yet: the first release is in progress. The plan is below.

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

## Planned commands

| Command | What it answers |
| --- | --- |
| `loomgraph build` | Builds or updates the graph of a folder, in `loomgraph-out/graph.json` |
| `loomgraph query "<question>"` | The nodes and links that answer a question |
| `loomgraph path <a> <b>` | How two nodes connect |
| `loomgraph explain <node>` | A node, its neighbours and where it is defined |
| `loomgraph status` | What the graph holds and what is still missing |

The languages are those that [Graphify](https://github.com/Graphify-Labs/graphify)
reads, each with a sample of code and the graph it must give as a test.

## Credits

loomgraph follows the design of Graphify by Safi Shamsi and the Graphify
contributors. Code carried over from it keeps its notice; see `NOTICE`.

## License

[Apache-2.0](LICENSE).
