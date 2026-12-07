**English** | [Русский](README.ru.md)

# loomgraph

[![CI](https://github.com/profax/loomgraph/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/profax/loomgraph/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/profax/loomgraph)](https://github.com/profax/loomgraph/releases)

A graph of a codebase and its documents that an agent can ask instead of
reading files: what calls this, how these two parts connect, what this
module is for. The same files always give the same graph, apart from the
links a model adds when asked.

> Early: `build`, `query`, `explain` and `path` work for Rust, Go,
> TypeScript, JavaScript, Python, Dart, C, C++ and Objective-C, Java,
> C#, PHP, Ruby, Kotlin, Swift, Scala, Groovy, Lua, Elixir, Zig, shell and PowerShell scripts, Astro components, SQL, Nix, Terraform, CSS and Markdown documents.

## Install

1. Download the archive for your system and processor from
   [Releases](https://github.com/profax/loomgraph/releases/latest):

   | System | Processor | Archive |
   | --- | --- | --- |
   | macOS | Apple silicon (M1 and later) | `loomgraph-<version>-aarch64-apple-darwin.tar.gz` |
   | macOS | Intel | `loomgraph-<version>-x86_64-apple-darwin.tar.gz` |
   | Linux, WSL | x86-64 (Intel or AMD) | `loomgraph-<version>-x86_64-unknown-linux-musl.tar.gz` |
   | Linux, WSL | Arm | `loomgraph-<version>-aarch64-unknown-linux-musl.tar.gz` |
   | Windows | x86-64 (Intel or AMD) | `loomgraph-<version>-x86_64-pc-windows-msvc.zip` |

   On Linux, WSL and macOS, `uname -m` prints the processor: `x86_64`, or
   `aarch64` or `arm64` for Arm and Apple silicon. The `.sha256` file next to
   an archive holds its checksum. To check that the archive was built from
   this repository by its release workflow, run this with the GitHub CLI:

   ```
   gh attestation verify loomgraph-*.tar.gz --repo profax/loomgraph
   ```

2. Unpack it and put the program in a folder on your `PATH`.

   On macOS, Linux and WSL, in the folder with the archive:

   ```
   tar -xzf loomgraph-*.tar.gz
   mkdir -p ~/.local/bin
   mv loomgraph-*/loomgraph ~/.local/bin/
   ```

   If a new terminal doesn't find `loomgraph`, add
   `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` (zsh, as on macOS) or
   `~/.bashrc` (bash).

   On Windows, right-click the archive in File Explorer and choose Extract
   All, move `loomgraph.exe` to a folder for programs, such as
   `C:\Users\you\bin`, and add that folder to `Path` in "Edit environment
   variables for your account".

   macOS doesn't start a program downloaded with a browser until Apple has
   checked it, and Apple hasn't checked loomgraph. If macOS says it can't
   verify `loomgraph`, or the terminal prints only `killed`, remove the mark
   macOS put on the file:

   ```
   xattr -d com.apple.quarantine ~/.local/bin/loomgraph
   ```

3. In a new terminal, connect it to your agents ([Agents](#agents) says what
   each one gets):

   ```
   loomgraph install
   ```

To upgrade, put the new program in place of the old one and run
`loomgraph install` again.

Instead of steps 1 and 2, you can build loomgraph from source. It needs git,
a C compiler and Rust 1.100 or later, takes a few minutes and goes to
`~/.cargo/bin`:

```
cargo install --locked --git https://github.com/profax/loomgraph loomgraph
```

## How it works

- **Nodes come from parsing only.** Code is read with tree-sitter grammars;
  documents give nodes from their headings, and edges from their links and
  the code names they mention. No model decides which nodes exist: they
  come from the files alone.
- **A model adds meaning on top.** `loomgraph link-docs` asks a model which
  files and definitions each section of the documents is about and adds an
  `about` edge for each. The model only picks among nodes that already
  exist. Each answer is checked (every file is in the tree, a name fits
  exactly one node) and stored under the hash of the section's own text: an
  unchanged section keeps its links and is not asked again while every node
  it is linked to exists, and a wrong answer is dropped and asked again on the next run. `loomgraph status`
  shows how many sections still wait.

## Commands

| Command | What it answers | |
| --- | --- | --- |
| `loomgraph build [folder]` | Builds the graph of a folder, in `loomgraph-out/graph.json` | Works |
| `loomgraph query "<question>"` | The nodes and links that answer a question | Works |
| `loomgraph explain <node>` | A node, where it is defined and every edge it has | Works |
| `loomgraph path <a> <b>` | The shortest chain of edges from one node to another | Works |
| `loomgraph view` | The graph as a page to browse, in `loomgraph-out/graph.html` | Works |
| `loomgraph mcp` | `query`, `explain`, `path` and linking the documents as MCP tools, for agents | Works |
| `loomgraph link-docs` | Asks a model what each section of the documents is about, and adds those links | Works |
| `loomgraph status` | What the graph holds, how many sections wait for a model's links and which files were not read | Works |

`build` reads the files that `.gitignore`, `.ignore` and your global git
ignore file don't exclude. Every file
is a node; code also gives its functions, methods, types and constants, and
links for what contains, calls, imports, implements and extends what, and
which constants a function reads. A call or a read is linked only when
exactly one definition fits it, so a link in the graph is never a guess.
A constant in TypeScript and JavaScript is a top-level `const`, or a `let`
named in capitals, that is not a function or a module bound by `require` or
`import()`; a `const` whose name is not in capitals (`stop`, `cardClass`) is read
only in a file that declares that name once, so a parameter or a local of
the same name never takes its links. In Python a name in capitals in a class
body is a constant of the class, read as `Kind.ADMIN`, `self.ADMIN` or
`cls.ADMIN`.
In Java, C#, PHP, Ruby, Rust, Python, Go, TypeScript, JavaScript, Kotlin,
Dart, Swift, Scala, Groovy and Zig a method called on a variable is looked up in the
type the variable is declared with (`Gson gson`, `var gson = new Gson()`,
`gson = Gson.new`) and the types it extends. A call on what a method returns
(`new GsonBuilder().setPrettyPrinting().create()`, `var gson = build()`)
takes the return type the method declares, or in Ruby the `Foo.new` its
body ends with, and a C# or Scala extension method counts as a method of the type it
extends. A call on a literal, on another
expression or on a variable of a type from outside the tree gives no link.
Lua declares no types, so there a call through a value is linked only when
the value is a module a `require` binds, a table of the file, a global
table or `self`. An Elixir call names its module or none: `Mod.f()` is read
through the file's `alias`es, a bare `f()` lands in its own module or one
the file imports, and a call through a variable gives no link.
A Markdown document gives a node for each heading, nested as the headings
are, and an edge for each link to a file or heading in the tree. A heading
is named by its file and the anchor GitHub gives it:
`docs/guide.md#install--setup`. A page without a `#` heading, as Starlight
and Astro write them, gets one from the `title` in its front matter, anchor
`_top`. Text in backticks that names a file in the
tree (`src/store.rs`, `store.rs:12`) or exactly one definition
(`Store::save`, `tax.Rate`, `open_store`, `run()`) gives a `mentions` edge
from its heading; a plain word such as `build` or `Windows` gives none.

`query` scores nodes by the words of the question found in their names and,
for less, in the comment just above a definition, then walks two steps
(`--depth`) from the best ones. A model's `about` link is walked only
from a section the question matches to its code, so the many sections about
a file don't crowd out the code around it. Name things as the code spells
them: `OrderClient`, `shipping_address`. The answer is cut to about 2000 tokens
(`--budget`); `--json` gives all of it.

`explain` and `path` take a node by its id, by its name as in the code
(`Store::save`, `save`), qualified by its file or folder as code names it
from elsewhere (`flags::parse`, `tax.Rate`), or by a file's path. A name
that fits several nodes lists them and exits with status 3, as `path` does
when both names are one node; a name that fits none lists close ones, if
there are any, and exits with status 4, as does a question that matches
nothing; two nodes with no path between them exit with 5. `explain` groups the
edges by kind (called by, calls, contained in and so on), and when a group
is too long for the budget, it counts the rest by file. Each call, read
or inheritance between definitions says what it rests on, `via`: the
`type` of the value, a written qualifier (`path`), an `import`, or only
the one definition by that name in the same `file`, an `imported-file`,
the `folder` or the whole `tree`, which is where the graph errs most.
`query` and `path` show it too, and `graph.json` keeps it. `path` follows the
edges' direction, as a call or an import goes, and may step from a
definition up to the file that holds it; when no such path exists, it says
so and gives the shortest path in any direction that does not pass through
a hub, a node with more links than 99% of the graph and at least 50. It
never passes through a library from outside the tree.

`view` writes the graph next to `graph.json` as one HTML file that opens
offline, with no server and nothing loaded from the network. Nodes are
colored by folder and laid out so that linked ones sit together; the least
certain links, by `folder` or `tree`, are dashed. Find a node by name,
select it to list its links, or keep only it and its neighbors; the filters
hide kinds of links and nodes. The page follows the system's light or dark
theme, or keeps the one you pick.

The graph is built the same way on every run: the same files, with the same
answers kept from a model, give the same bytes in `graph.json`.

`query`, `explain`, `path` and `view` don't need `build` first. They use the
graph of the nearest folder, the current one or one above it, that has a
graph or a `.git`, and build it when it is missing, when a file was added
or removed since, when a file it reads was saved since, or when loomgraph
itself changed. A file it doesn't read, such as a log, counts only by its
path: one that grows doesn't make the next question build again. The home folder,
or one above it, is never that folder, even under git: its graph would take
in everything outside a repository. A build parses again only the files
whose text changed, keeping the rest from the last build in
`loomgraph-out/parsed.jsonl`, and links the whole tree as before, so the
graph is the one a build from nothing gives. On 1,500 files the check takes
about 0.1 s, a build from nothing about 2 s and one after a file was saved
about 0.5 s. `loomgraph-out/` carries
its own `.gitignore`, so git leaves it alone. `--graph <file>` reads a graph
as it is.

`mcp` serves `query`, `explain` and `path` as tools of a Model Context
Protocol server on stdin and stdout. A call reads the graph of the folder the
agent runs in, or of the `project` it names inside that folder, and builds
it first as the commands do. The server speaks the 2026-07-28 protocol and the handshake of
the versions before it. Two more tools let an agent without Claude Code do
what `link-docs` does in its own session: `sections_to_link` gives the next
sections that wait, with the list of the tree's files, and `link_sections`
takes the agent's answer and checks it the same way. For Antigravity,
`install` allows only the first three without asking.

`link-docs` asks through Claude Code's own program, `claude`, signed in as
you are: with your Claude subscription, or with your API key when
`ANTHROPIC_API_KEY` is set. It needs no key of its own. Each call runs in a
new folder of its own, which on Linux and macOS only you can open, with no tools, settings, hooks or MCP servers, so none of your
setup goes along, and nothing a document says can make the model act. Only
sections with no answer, or whose answer names a node that is gone, are
asked, up to 30 in a call. The list of the
tree's files goes in the system prompt, which the model keeps in its cache
from one call to the next. `--model` picks the model (`haiku` by default),
`--calls` caps the calls of one run, and `--dry-run` shows how much would be
sent and asks nothing. A call that fails or gives an answer that can't be
read stops the run with exit status 1 and says why; the answers before it
are kept and go into the graph. On a project of 1,500 files with 162 sections, the
first run took 7 calls and 2.5 minutes: 371,000 tokens in, two thirds of
them from the cache, and 33,000 out. A section's own document
never counts as what it is about. The answers are kept in
`loomgraph-out/about.json`, and `explain` shows their links as "About, by a
model" and "Described by, says a model". If that file can't be read, or is
a link rather than a file, the graph is built without them and says so,
`link-docs` asks nothing and leaves the file as it is, `sections_to_link`
fails and names the file, and `status` says the answers can't be read
instead of counting the sections. `LOOMGRAPH_CLAUDE` names the program when it isn't `claude` on the path. `status` gives the graph's size,
how many sections a model linked, found about nothing in the tree, or
still has to answer, and the first few files the last build left unread:
over 1 MiB, not UTF-8, with a path that is not UTF-8, or in a folder that
can't be opened. `build` names them all; `query`, `explain`, `path` and
`view`, when they build the graph, say how many on stderr, the MCP server in its answer to the call
that built it, and the plugin's hooks when a session starts and at the
first search.

## Agents

```
loomgraph install
```

connects loomgraph to the agents it finds on this machine: Claude Code gets
the plugin, Antigravity the MCP server and a plugin of its own, Codex, Gemini
CLI and Cursor the MCP server. An agent that isn't there is skipped. Run it again after loomgraph moves or is upgraded;
`loomgraph uninstall` takes it all back.

**Claude Code.** The plugin in `plugin/` has Claude ask the graph before it
searches files, and brings the graph up to date when a session starts. It needs `loomgraph` on `PATH`;
`install` says when `PATH` doesn't lead to it.
`install` keeps a copy in the user's data folder, which Claude Code reads in
place; without `install`, it comes from this repository:

```
/plugin install loomgraph --marketplace profax/loomgraph
```

Its skill tells Claude when the graph answers better than a search and lets
it run `query`, `explain` and `path` without asking. When a session starts in
a project, one hook tells Claude about the graph and another brings the graph
up to date in the background. The first time in a session that Claude or a
subagent searches the code or opens a source file, a third hook reminds it of
the graph. Told only by the skill, a model tends to search first; told when
the session starts, it asks the graph first.

**Antigravity** gets the server with `agy mcp add` and, with `agy plugin
install`, a plugin in its own form that `install` writes next to Claude's:
a skill that names the server's tools and a hook that tells the agent
about the graph when a session starts. It also allows the graph's three tools in Antigravity's
`settings.json`, as the skill does for Claude: with no one to ask, as in
`agy -p`, Antigravity refuses a tool that no rule allows, and the agent goes
on without the graph. Antigravity runs hooks one at a time and waits for each, so
there the first question builds the graph rather than a hook in the
background, and there is no reminder at the first search: a hook before a
tool can only allow or refuse it.

**Codex, Gemini CLI and Cursor** run `loomgraph mcp`. `install` adds it with
`codex mcp add` and `gemini mcp add --scope user`, and to `~/.cursor/mcp.json`
for Cursor, which keeps the rest of the file as it was. The server is named by
the program's full path, so an agent started outside a shell finds it too.

## Languages

Rust, Go, TypeScript and TSX, JavaScript and JSX, Python, Dart, C, C++ and
Objective-C, Java, C#, PHP, Ruby, Kotlin, Swift, Scala, Groovy and Gradle scripts, Lua, Elixir, Zig, Bash, PowerShell, Astro, SQL (in `.sql` files and the tables a string of code creates), Nix (functions,
systemd units, imports and packages), Terraform (resources, data sources, variables, locals,
outputs and modules, and the references between them), CSS (classes and custom properties, and the markup
and scripts that name them), the scripts of `package.json` and the jobs of
GitHub Actions workflows; Markdown for documents. A file with no extension
is read in the language of the program its first line names, as
`#!/usr/bin/env python3` or `#!/bin/sh` do: Python, shell, Node.js, Ruby,
PHP, Lua, Elixir and PowerShell. Each comes with a sample project and the graph it must give, in `loomgraph/tests/samples/`.
The goal is every language [Graphify](https://github.com/Graphify-Labs/graphify)
reads, and a few it doesn't, such as Nix. A language is a tree-sitter grammar and a query; see
`loomgraph/queries/README.md`.

## Accuracy

The calls in the graph are checked against a compiler's. A
[SCIP](https://github.com/scip-code/scip) index, such as `rust-analyzer scip`
or `scip-typescript` writes, lists every call as the compiler resolved it,
and `accuracy/` compares the two on open projects pinned to a commit. Swift
has no SCIP indexer: there the index is the store the compiler writes during
a build, read through the toolchain's `libIndexStore`.

| Project | Language | Precision | Recall |
| --- | --- | --- | --- |
| loomgraph | Rust | 99.6% | 95.4% |
| [ripgrep](https://github.com/BurntSushi/ripgrep) | Rust | 99.8% | 84.9% |
| [cobra](https://github.com/spf13/cobra) | Go | 99.9% | 99.5% |
| [ky](https://github.com/sindresorhus/ky) | TypeScript | 100.0% | 100.0% |
| [click](https://github.com/pallets/click) | Python | 98.1% | 94.0% |
| [ws](https://github.com/websockets/ws) | JavaScript | 95.9% | 94.3% |
| [postgresql-dart](https://github.com/isoos/postgresql-dart) | Dart | 91.1% | 93.4% |
| [picnic](https://github.com/JakeWharton/picnic) | Kotlin | 100.0% | 98.2% |
| [swift-argument-parser](https://github.com/apple/swift-argument-parser) | Swift | 99.0% | 96.6% |

Precision is the share of the graph's calls the compiler confirms, recall
the share of the compiler's calls the graph finds. A call is a name
followed by `(`: a function passed as a value is not counted, and neither
is a call from outside any function the compiler names, such as one in an
anonymous callback at the top of a file; `f { … }`, a closure passed to `f`,
is a call. A method
called on a value lands on the type the code gives the value, or nowhere:
most of what is missed is a value whose type only the compiler infers,
such as a loop variable. A function a decorator makes, such as `cli` of
`@click.group()`, has the type the decorator says it returns. In Kotlin, a
bare name in a closure written for `Foo.() -> Unit`, as in `table { row() }`,
is first looked up on `Foo`, `x.apply { … }` gives back `x`, and a factory
`fun Cell(…)` beside `class Cell` is a node of its own: `Cell(…)` inside the
class is the constructor, elsewhere the factory. A call in a Kotlin
property's initializer, which the index puts in the property's getter,
counts as its class's. In Swift, a bare name is looked up in the types
around the call from the innermost out, and `Tool.parse()` reaches a method
a protocol's extension gives `Tool`. A method an extension adds to a type
outside the tree, such as `String` or `XCTest`, serves a value of an
outside type and a bare name in a type that inherits from outside, as in a
test calling the helpers of `extension XCTest`. `@Option(…)` on a property
calls the wrapper's initializer, and `case value(String)` is a method of
its enum, called as `.value("a")`. `.f(…)` without a type before the dot
is a member of the type its place expects: the parameter it is passed for,
an initializer's included, the type a property declares, or what the
function returns; in an array literal, one value of that array, or what an
`init(arrayLiteral:)` takes many of, and `.init(…)` builds that type.
Argument labels are part of a Swift
name: `xs.append(y)` is not `append(optional:)`. CI keeps every
project at or above the floors in `accuracy/projects.toml`; `cargo run --release -p accuracy --
run` measures them and gives the precision of each `via`.

Reads of constants are checked the same way where a SCIP index gives them: a
pair is a definition reading a constant the graph has a node for, and a
write is not a read.

| Project | Language | Precision | Recall |
| --- | --- | --- | --- |
| loomgraph | Rust | 100.0% | 89.8% |
| [ripgrep](https://github.com/BurntSushi/ripgrep) | Rust | 99.0% | 58.9% |
| [ky](https://github.com/sindresorhus/ky) | TypeScript | 100.0% | 100.0% |
| [click](https://github.com/pallets/click) | Python | 95.9% | 100.0% |
| [ws](https://github.com/websockets/ws) | JavaScript | 100.0% | 100.0% |

cobra reads its Go constants by a bare name, which the graph does not look
up, since a local can carry the same name. What click's graph has and its
index lacks is code the index does not see: the bodies of `@overload`
functions after the first, and code past a `sys.platform` check.

## Credits

loomgraph follows the design of Graphify by Safi Shamsi and the Graphify
contributors. Code carried over from it keeps its notice; see `NOTICE`.

## License

[Apache-2.0](LICENSE).
