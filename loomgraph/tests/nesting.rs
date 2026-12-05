//! Files nested far deeper than code is written: 100,000 brackets fit in
//! well under the 1 MiB a file is read up to. Reading one must not
//! overflow the stack of the thread that reads it, whose size is the
//! default 2 MiB here as in the build's worker threads.

use loomgraph::extract::extract;
use loomgraph::lang::Lang;

const DEPTH: usize = 100_000;

/// `open` written `depth` times, then `inner`, then `close` as many times.
fn nested(open: &str, inner: &str, close: &str, depth: usize) -> String {
    format!("{}{inner}{}", open.repeat(depth), close.repeat(depth))
}

/// Whether `code` reads to the end and gives a definition named `name`.
fn reads(lang: Lang, code: &str, name: &str) -> bool {
    extract(lang, code).defs.iter().any(|d| d.name == name)
}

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

// The type of the value a method is called on, read from a type or a path
// written far deeper than code is.

#[test]
fn a_deep_rust_reference_type_is_read() {
    let ty = nested("& ", "Foo", "", DEPTH);
    let code = format!("fn f(x: {ty}) {{\n    x.go();\n}}\n");
    assert!(reads(Lang::Rust, &code, "f"));
}

#[test]
fn a_deep_rust_wrapper_type_is_read() {
    let ty = nested("Box<", "Foo", "> ", DEPTH);
    let code = format!("fn f(x: {ty}) {{\n    x.go();\n}}\n");
    assert!(reads(Lang::Rust, &code, "f"));
}

#[test]
fn a_deep_typescript_type_is_read() {
    let ty = nested("(", "Foo", ")", DEPTH);
    let code = format!("function f(x: {ty}) {{\n    x.go();\n}}\n");
    assert!(reads(Lang::TypeScript, &code, "f"));
}

#[test]
fn a_deep_typescript_pattern_is_read() {
    let pattern = nested("[", "x", "]", DEPTH);
    let code = format!("function f(y) {{\n    const {pattern} = y;\n    x.go();\n}}\n");
    assert!(reads(Lang::TypeScript, &code, "f"));
}

#[test]
fn a_deep_jsdoc_type_is_read() {
    let ty = nested("Promise<", "Foo", ">", DEPTH / 10);
    let code = format!("/** @param {{{ty}}} x */\nfunction f(x) {{\n    x.go();\n}}\n");
    assert!(reads(Lang::JavaScript, &code, "f"));
}

#[test]
fn a_deep_go_pointer_type_is_read() {
    let ty = nested("*", "Foo", "", DEPTH);
    let code = format!("package p\n\nfunc f(x {ty}) {{\n\tx.Go()\n}}\n");
    assert!(reads(Lang::Go, &code, "f"));
}

#[test]
fn a_deep_go_slice_type_is_read() {
    let ty = nested("[]", "Foo", "", DEPTH);
    let code = format!("package p\n\nfunc f(x {ty}) {{\n\tx.Go()\n}}\n");
    assert!(reads(Lang::Go, &code, "f"));
}

#[test]
fn a_deep_python_annotation_is_read() {
    let ty = nested("(", "Foo", ")", DEPTH);
    let code = format!("def f(x: {ty}):\n    x.go()\n");
    assert!(reads(Lang::Python, &code, "f"));
}

#[test]
fn type_variables_bound_to_each_other_are_read() {
    let code = "from typing import TypeVar\n\nT = TypeVar(\"T\", bound=U)\nU = TypeVar(\"U\", bound=T)\n\n\ndef f(x: T):\n    x.go()\n";
    assert!(reads(Lang::Python, code, "f"));
}

#[test]
fn a_deep_python_pattern_is_read() {
    let pattern = nested("[", "a", "]", DEPTH);
    let code = format!("def f(xs):\n    for {pattern} in xs:\n        a.go()\n");
    assert!(reads(Lang::Python, &code, "f"));
}

#[test]
fn a_deep_dart_future_type_is_read() {
    let ty = nested("Future<", "Foo", "> ", DEPTH);
    let code = format!("void f({ty} x) {{\n  x.go();\n}}\n");
    assert!(reads(Lang::Dart, &code, "f"));
}

#[test]
fn a_deep_zig_pointer_type_is_read() {
    // `u8`, not `Foo`: a name walks up to the file's top, which takes time
    // that grows with the square of the depth.
    let ty = nested("?* ", "u8", "", DEPTH);
    let code = format!("fn f(x: {ty}) void {{\n    x.go();\n}}\n");
    assert!(reads(Lang::Zig, &code, "f"));
}

#[test]
fn a_deep_swift_path_is_read() {
    let path = nested("A.", "A", "", DEPTH);
    let code = format!("func f() {{\n    {path}().go()\n}}\n");
    assert!(reads(Lang::Swift, &code, "f"));
}

#[test]
fn a_deep_swift_array_argument_is_read() {
    let array = nested("[", ".make()", "]", DEPTH / 10);
    let code = format!("func f() {{\n    g(x: {array})\n}}\n");
    assert!(reads(Lang::Swift, &code, "f"));
}

#[test]
fn a_deep_kotlin_type_is_read() {
    let ty = nested("(", "Foo", ")", DEPTH);
    let code = format!("fun f(x: {ty}) {{\n    x.go()\n}}\n");
    assert!(reads(Lang::Kotlin, &code, "f"));
}

#[test]
fn a_deep_kotlin_path_is_read() {
    let path = nested("A.", "A", "", DEPTH);
    let code = format!("fun f() {{\n    {path}().go()\n}}\n");
    assert!(reads(Lang::Kotlin, &code, "f"));
}

#[test]
fn a_deep_groovy_path_is_read() {
    // A tenth: reading a path this long takes time that grows faster than
    // its length.
    let path = nested("A.", "A", "", DEPTH / 10);
    let code = format!("class C {{\n    def f() {{\n        {path}.make()\n    }}\n}}\n");
    assert!(reads(Lang::Groovy, &code, "f"));
}

#[test]
fn a_deep_scala_type_is_read() {
    let ty = nested("", "Foo", "[A]", DEPTH);
    let code = format!("object O {{\n  def f(x: {ty}) = x.go()\n}}\n");
    assert!(reads(Lang::Scala, &code, "f"));
}

#[test]
fn a_deep_scala_path_is_read() {
    // A tenth, as for Groovy.
    let path = nested("A.", "A", "", DEPTH / 10);
    let code = format!("object O {{\n  def f() = {path}.make()\n}}\n");
    assert!(reads(Lang::Scala, &code, "f"));
}
