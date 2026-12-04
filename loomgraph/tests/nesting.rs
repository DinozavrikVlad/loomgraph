//! Files nested far deeper than code is written: 100,000 brackets fit in
//! well under the 1 MiB a file is read up to. Reading one must not
//! overflow the stack of the thread that reads it, whose size is the
//! default 2 MiB here as in the build's worker threads.

use loomgraph::extract::extract;
use loomgraph::lang::Lang;

const DEPTH: usize = 100_000;

#[test]
fn deeply_nested_javascript_is_read() {
    let code = format!(
        "const items = 1;\nconst x = {}items{};\n",
        "[".repeat(DEPTH),
        "]".repeat(DEPTH)
    );
    let facts = extract(Lang::JavaScript, &code);
    assert!(facts.defs.iter().any(|d| d.name == "x"));
}

#[test]
fn deeply_nested_rust_is_read() {
    let code = format!(
        "fn f() -> u32 {{\n    {}1{}\n}}\n",
        "(".repeat(DEPTH),
        ")".repeat(DEPTH)
    );
    let facts = extract(Lang::Rust, &code);
    assert!(facts.defs.iter().any(|d| d.name == "f"));
}

#[test]
fn deeply_nested_rust_modules_are_read() {
    let code = format!(
        "{}fn inner() {{}}\n{}",
        "mod m {\n".repeat(DEPTH / 10),
        "}\n".repeat(DEPTH / 10)
    );
    let facts = extract(Lang::Rust, &code);
    assert!(facts.defs.iter().any(|d| d.name == "inner"));
}

#[test]
fn a_macro_with_deeply_nested_tokens_is_read() {
    let code = format!(
        "macro_rules! check {{\n    ($name:ident) => {{ {}fn $name() {{}}{} }};\n}}\n",
        "(".repeat(DEPTH / 10),
        ")".repeat(DEPTH / 10)
    );
    let facts = extract(Lang::Rust, &code);
    assert!(facts.defs.iter().any(|d| d.name == "check"));
}
