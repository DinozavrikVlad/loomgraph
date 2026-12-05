//! The names that `Cargo.toml`, `pubspec.yaml` and `go.mod` give their
//! package, written with a trailing comment or in single quotes: a call
//! across packages still lands. Each tree defines the called function in
//! two packages, so only the package's name tells them apart.

mod common;

use common::Scratch;
use loomgraph::build::build;

fn calls(tree: &Scratch, source: &str, target: &str) -> bool {
    let (graph, _) = build(&tree.0).expect("the tree builds");
    graph
        .edges
        .iter()
        .any(|e| e.relation == "calls" && e.source == source && e.target == target)
}

fn rust_tree(name_line: &str, dependency_line: &str) -> Scratch {
    let tree = Scratch::new();
    tree.save(
        "Cargo.toml",
        "[workspace]\nmembers = [\"app\", \"util\", \"other\"]\n",
        0,
    );
    tree.save(
        "app/Cargo.toml",
        &format!("[package]\nname = \"app\"\n\n[dependencies] # local\n{dependency_line}\n"),
        0,
    );
    tree.save(
        "app/src/main.rs",
        "fn main() {\n    util_lib::helper();\n}\n",
        0,
    );
    tree.save("util/Cargo.toml", &format!("[package]\n{name_line}\n"), 0);
    tree.save("util/src/lib.rs", "pub fn helper() {}\n", 0);
    tree.save("other/Cargo.toml", "[package]\nname = \"other\"\n", 0);
    tree.save("other/src/lib.rs", "pub fn helper() {}\n", 0);
    tree
}

#[test]
fn a_crate_name_with_a_comment_or_single_quotes_is_read() {
    for (name, dependency) in [
        (
            "name = \"util-lib\" # the library",
            "util-lib = { path = \"../util\" }",
        ),
        ("name = 'util-lib'", "util-lib = { path = '../util' }"),
    ] {
        let tree = rust_tree(name, dependency);
        assert!(
            calls(&tree, "app/src/main.rs::main", "util/src/lib.rs::helper"),
            "{name} / {dependency}"
        );
    }
}

#[test]
fn a_go_module_with_a_comment_is_read() {
    let tree = Scratch::new();
    tree.save(
        "go.mod",
        "module example.com/m // the module\n\ngo 1.24\n",
        0,
    );
    tree.save(
        "main.go",
        "package main\n\nimport \"example.com/m/util\"\n\nfunc main() {\n\tutil.Helper()\n}\n",
        0,
    );
    tree.save("util/util.go", "package util\n\nfunc Helper() {}\n", 0);
    tree.save("other/util.go", "package util\n\nfunc Helper() {}\n", 0);
    assert!(calls(&tree, "main.go::main", "util/util.go::Helper"));
}

#[test]
fn a_dart_package_name_with_a_comment_is_read() {
    let tree = Scratch::new();
    tree.save("app/pubspec.yaml", "name: app # the app\n", 0);
    tree.save(
        "app/lib/main.dart",
        "import 'package:app/a.dart';\n\nvoid main() {\n  hello();\n}\n",
        0,
    );
    tree.save("app/lib/a.dart", "void hello() {}\n", 0);
    tree.save("app/lib/b.dart", "void hello() {}\n", 0);
    assert!(calls(
        &tree,
        "app/lib/main.dart::main",
        "app/lib/a.dart::hello"
    ));
}
