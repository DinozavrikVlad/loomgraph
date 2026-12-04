# Contributing

Bug reports and pull requests are welcome. For a larger change, open an issue
first so we can agree on the approach before you write it.

## Layout

- `loomgraph/`: the program.
- `checks/`: tests of the repository itself.
- `accuracy/`: the graph's calls and reads of constants against a
  compiler's SCIP index, for the
  projects in `accuracy/projects.toml`. `cargo run --release -p accuracy --
  run --check` measures them and fails below a floor; `--sample 12` shows
  pairs only one side has. Indexing this repository needs rust-analyzer,
  which `rust-toolchain.toml` installs; the other projects also need git,
  Node.js, Go, Dart and a JDK, and run code from their repositories and from the
  indexers' packages.

## Checks

Run these before you push. CI runs the same ones.

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Every Cargo command that builds runs with `--locked`: a change to the
dependencies comes with the `Cargo.lock` that a plain `cargo build` writes.

`cargo test -p checks` tests the repository itself: it lists the tracked
files with git and reads every commit message, so it needs a git clone with
the full history.

## Conventions

- Text in the repository, commit messages included, is plain American
  English. `README.ru.md` mirrors `README.md`; change both in the same commit.
- Commits carry no co-author lines and no tool signatures.
- Code carried over from Graphify says so at the top of the file and keeps
  Graphify's notice.
