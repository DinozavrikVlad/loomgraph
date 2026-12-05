# Changelog

Notable changes, newest first.

## Unreleased

- `loomgraph build`: the graph of a folder from tree-sitter parsing, for
  the languages the README lists, and of Markdown documents:
  their headings (a front matter `title` when there is no `#` heading),
  their links and the files and definitions their code
  spans name.
- `loomgraph query`: the part of the graph that answers a question.
- `query`, `explain`, `path` and `view` build the graph of the repository
  they run in, and build it again when its files or loomgraph change.
- A build parses again only the files whose text changed since the last
  build and gives the same graph as a build from nothing.
- `loomgraph explain`: a node and every edge it has, grouped by kind.
- Each call, read and inheritance says what it rests on, `via`, from the
  value's type down to the one definition by that name in the tree.
- `loomgraph path`: the shortest chain of edges between two nodes.
- `loomgraph mcp`: `query`, `explain` and `path` as tools of an MCP server
  on stdin and stdout.
- A Claude Code plugin: a skill for when to ask the graph, hooks that tell
  Claude about it and bring it up to date when a session starts, and one
  that reminds Claude of it the first time a session or a subagent searches
  the code or opens a source file.
- `loomgraph install` and `uninstall`: the plugin for Claude Code, the MCP
  server, a plugin of its own and leave to call the graph's tools for
  Antigravity, and the MCP server for
  Codex, Gemini CLI and Cursor, for every agent found.
- `loomgraph link-docs`: asks a model, through Claude Code as the user is
  signed in, which files and definitions each section of the documents is
  about, checks the answer and adds `about` edges; a section is asked again
  only when its text changes or a file or definition it was linked to is
  gone.
- `loomgraph status`: the graph's size, how many sections a model
  linked or still has to answer, and the first files the last build left
  unread.
- `loomgraph mcp`: `sections_to_link` and `link_sections`, for an agent
  without Claude Code to link the documents in its own session.
- `loomgraph view`: the graph as one HTML page that opens offline, with
  search, the links of a node, filters and a light or dark theme.
- The repository: license, checks and CI.
- `accuracy/`: the graph's calls measured against a compiler's SCIP index,
  or a Swift build's index store, with floors CI holds.
