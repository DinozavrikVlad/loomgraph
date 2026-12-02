# Code

Start at `run()` in `src/lib.rs:1`; `Store::save` writes, `open_store`
opens and `backup::save` copies. `store.rs` alone, `/src/backup.rs` from the
root, `guide.md` next to this page and the folder `../docs/` count too.

## Names that are no edge

`save` and `Store` are plain words, `save()` fits two functions,
`MissingName` names nothing, `std::fs::read` is outside the tree, `src/missing.rs` is no file,
`*.rs` is a pattern and `~/src/lib.rs` is outside. [`src/lib.rs`](../src/lib.rs)
is a link, not a mention.

```rust
run();
```
