# Contributing

Bug reports and pull requests are welcome. For a larger change, open an issue
first so we can agree on the approach before you write it.

## Layout

- `loomgraph/`: the program.
- `loomgraph/queries/`: the tree-sitter queries, one or more for each
  language; `loomgraph/queries/README.md` lists the capture names the
  program reads.
- `plugin/` and `.claude-plugin/`: the Claude Code plugin and the
  marketplace that names it. The program carries a copy of them, so a
  change there changes what `loomgraph install` writes.
- `DESIGN.md`: the look of the page `loomgraph view` writes.
- `checks/`: tests of the repository itself.
- `accuracy/`: the graph's calls and reads of constants against a
  compiler's SCIP index, or for Swift its index store, for the
  projects in `accuracy/projects.toml`. `cargo run --release --locked -p
  accuracy -- run --check` measures them and fails below a floor; `--sample
  12` shows pairs only one side has. Indexing this repository needs
  rust-analyzer, which `rust-toolchain.toml` installs; the other projects
  also need git, Node.js, Go, Dart, a JDK, Swift, curl and shasum, and run
  code from their repositories and from the indexers' packages.

## Checks

Run these before you push. CI runs the same ones, the tests on Linux, macOS
and Windows, and measures this repository against its floors in
`accuracy/projects.toml`.

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

CI also checks the dependencies with `cargo deny` against `deny.toml`:
licenses, banned crates and sources on every push, advisories once a week.
If you change the dependencies and have `cargo-deny` installed, run
`cargo deny check` too.

Every Cargo command that builds runs with `--locked`: a change to the
dependencies comes with the `Cargo.lock` that a plain `cargo build` writes.

`cargo test -p checks` tests the repository itself: it lists the tracked
files with git and reads every commit message, so it needs a git clone with
the full history.

## Adding a language

- `loomgraph/Cargo.toml` and `Cargo.lock`: the grammar's crate.
- `loomgraph/src/lang.rs`: a variant of `Lang`, in `Lang::ALL` and its
  length, at the place `index` gives it; the extensions in `Lang::of`;
  `name`, `grammar` and `source`; and the switches that apply to it
  (`ecma`, `reaches`, `sourced`, `reads_in_file`, `local_functions`,
  `script_functions`, `lexical`, `implicit_this`).
- `loomgraph/queries/<lang>.scm`: the query, with the capture names of
  `loomgraph/queries/README.md`.
- `loomgraph/src/receiver/`: for typed values, an arm in `receiver::of` and,
  if needed, a module of its own.
- `loomgraph/src/extract.rs`: for what a query can't say, a reader of its
  own, called where the other languages' are.
- `loomgraph/src/resolve/imports.rs`: an arm in `import` that says which
  file or files an import of this language names.
- `loomgraph/tests/samples/<lang>/`, `loomgraph/tests/samples/<lang>.graph`
  and a test in `loomgraph/tests/languages.rs`: a sample project and the
  graph it must give, written with `LOOMGRAPH_BLESS=1`; read the diff of the
  `.graph` file line by line before committing it.
- `README.md` and `README.ru.md` (the note at the top and "Languages") and
  `CHANGELOG.md`.
- `accuracy/projects.toml`: if an indexer exists, a project to measure
  against.

## Releasing

Raise the version in `loomgraph/Cargo.toml`, `Cargo.lock` and
`plugin/.claude-plugin/plugin.json`, and add the section to the top of
`CHANGELOG.md`, with "(unreleased)" after the version until the release;
`cargo test --workspace --locked` fails while any of them disagree. When you
release, put the date in place of "(unreleased)", tag a commit on `main` with
`v<version>`, and push the tag. The release workflow runs the checks, builds
the archives and publishes the release once all of them are in. It refuses a
tag that disagrees with the version, a section still marked unreleased, and a
tag off `main`: the marketplace serves the plugin from `main`.

## Conventions

- Text in the repository, commit messages included, is plain American
  English. `README.ru.md` mirrors `README.md`; change both in the same commit.
- Commits carry no co-author lines and no tool signatures.
- Code carried over from Graphify says so at the top of the file and keeps
  Graphify's notice.
