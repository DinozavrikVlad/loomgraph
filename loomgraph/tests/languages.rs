//! Each language has a sample project under `tests/samples/<lang>/` and the
//! graph it must give in `tests/samples/<lang>.graph`. To accept a change on
//! purpose, run with `LOOMGRAPH_BLESS=1`, then read the diff of the
//! `.graph` file line by line before committing it.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use loomgraph::build::build;
use loomgraph::graph::Graph;
use loomgraph::lang::Lang;
use loomgraph::query::{Options, query};

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples")
}

fn listing(graph: &Graph) -> String {
    let mut out = String::new();
    for n in &graph.nodes {
        let _ = match n.line {
            0 => write!(out, "node {} {}", n.kind, n.id),
            line => write!(out, "node {} {} L{line}", n.kind, n.id),
        };
        if !n.words.is_empty() {
            let _ = write!(out, " [{}]", n.words.join(" "));
        }
        out.push('\n');
    }
    for e in &graph.edges {
        let _ = match e.via {
            None => writeln!(out, "edge {} {} -> {}", e.relation, e.source, e.target),
            Some(via) => writeln!(
                out,
                "edge {} {} -> {} via {}",
                e.relation,
                e.source,
                e.target,
                via.name()
            ),
        };
    }
    out
}

fn check(lang: &str) {
    let (graph, _) = build(&samples().join(lang)).expect("the sample builds");
    let got = listing(&graph);
    let expected = samples().join(format!("{lang}.graph"));
    if std::env::var_os("LOOMGRAPH_BLESS").is_some() {
        std::fs::write(&expected, &got).expect("the expected graph is written");
        return;
    }
    let want = std::fs::read_to_string(&expected).unwrap_or_default();
    // Line by line, so a failure names what changed instead of two walls of text
    let missing: Vec<&str> = want
        .lines()
        .filter(|l| !got.lines().any(|g| g == *l))
        .collect();
    let extra: Vec<&str> = got
        .lines()
        .filter(|l| !want.lines().any(|w| w == *l))
        .collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "{lang}: missing {missing:#?}\nnot expected {extra:#?}"
    );
}

/// The languages of the files under `dir`, a sample whose root is `root`,
/// as a build reads them.
fn languages_in(root: &Path, dir: &Path, found: &mut BTreeSet<Lang>) {
    for entry in std::fs::read_dir(dir).expect("the sample's folder is listed") {
        let path = entry.expect("the sample's folder is listed").path();
        if path.is_dir() {
            languages_in(root, &path, found);
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .expect("the file is in the sample")
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(lang) = Lang::of(&rel) {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            found.insert(lang.refined(&rel, &text));
        }
    }
}

/// Every language has a file in a sample that has an expected graph, so
/// some test reads it.
#[test]
fn every_language_has_a_sample() {
    let mut found = BTreeSet::new();
    for entry in std::fs::read_dir(samples()).expect("the samples are listed") {
        let dir = entry.expect("the samples are listed").path();
        if dir.is_dir() && dir.with_extension("graph").is_file() {
            languages_in(&dir, &dir, &mut found);
        }
    }
    let missing: Vec<Lang> = Lang::ALL
        .into_iter()
        .filter(|l| !found.contains(l))
        .collect();
    assert!(missing.is_empty(), "no sample for {missing:?}");
}

#[test]
fn rust() {
    check("rust");
}

/// A call lands only in its own crate or one it depends on; a method called
/// on a value lands on the value's declared type; `mod common;` in a test
/// crate is `tests/common/mod.rs`.
#[test]
fn rust_workspace() {
    check("rust-workspace");
}

#[test]
fn go() {
    check("go");
}

#[test]
fn typescript() {
    check("typescript");
}

#[test]
fn javascript() {
    check("javascript");
}

#[test]
fn python() {
    check("python");
}

/// `source` makes a file's functions callable; running a script does not.
#[test]
fn bash() {
    check("bash");
}

/// The frontmatter, scripts and template expressions read as TSX; markup,
/// comments and styles give nothing.
#[test]
fn astro() {
    check("astro");
}

/// Tables, views and functions; a statement that names a table references
/// it, wherever it was created.
#[test]
fn sql() {
    check("sql");
}

/// `package:` imports resolve through `pubspec.yaml`; a `part` belongs to its
/// library.
#[test]
fn dart() {
    check("dart");
}

/// C and C++ together: a header found by its path, a method defined out of
/// its class, a call to an inherited method without `this->`.
#[test]
fn cpp() {
    check("cpp");
}

#[test]
fn kotlin() {
    check("kotlin");
}

/// An extension adds methods to the type it names.
#[test]
fn swift() {
    check("swift");
}

/// Like a shell script: a dot-sourced file's functions are callable, a
/// script run with `&` is not.
#[test]
fn powershell() {
    check("powershell");
}

/// Functions and constants a `let` binds, systemd units, `imports` and
/// `import`, scripts a module runs, and packages from nixpkgs.
#[test]
fn nix() {
    check("nix");
}

/// Classes and custom properties; markup and scripts that name a class
/// reference it, unless two style sheets define it.
#[test]
fn css() {
    check("css");
}

/// On top of C: classes, categories, protocols, and messages to `self`, to a
/// class and to a value.
#[test]
fn objc() {
    check("objc");
}

/// Imports by the usual layout, a static import, calls to the class's own
/// and inherited methods without `this.`, constants read through a class.
#[test]
fn java() {
    check("java");
}

/// A `using` imports the namespace that files declare; `IName` in a base
/// list is an interface, another name the base class.
#[test]
fn csharp() {
    check("csharp");
}

/// A class found by its PSR-4 path, a function by `use function`, a file
/// by `require`; calls through `$this`, `self::` and a class.
#[test]
fn php() {
    check("php");
}

/// `require_relative` and `require` from `lib/`; a mixed-in module's
/// methods are callable without `self.`, like a superclass's.
#[test]
fn ruby() {
    check("ruby");
}

/// A method called on a value lands on the value's declared type: a
/// parameter, a `val`, a member, a typed case, what a method returns, or
/// the type an extension method extends. An object is a type, and an
/// import of its member binds the member's name.
#[test]
fn scala() {
    check("scala");
}

/// Read as Java: a method called on a value lands on its declared type,
/// or for `def` on what builds it. A Gradle script is Groovy.
#[test]
fn groovy() {
    check("groovy");
}

/// A module is the table its file returns, reached through the name a
/// `require` binds; a `local` function is seen only in its file, and a call
/// through a value of no known type lands nowhere.
#[test]
fn lua() {
    check("lua");
}

/// A call names its module or none: `Mod.f()` is read through the file's
/// `alias`es, a bare `f()` is the module's own or an import's. The clauses
/// of a function are one node, and a `defp` is seen only in its module.
#[test]
fn elixir() {
    check("elixir");
}

/// A method called on a value lands on its declared type, `Self` being
/// the struct around; a bare call names only the file's own functions or
/// the struct's, and a function that is not `pub` is seen only in its
/// file.
#[test]
fn zig() {
    check("zig");
}

/// Terraform: a reference names a block of the module, which is the
/// folder; `module.x.y` reads the output `y` of the folder that the
/// `module "x"` block's `source` names.
#[test]
fn hcl() {
    check("hcl");
}

/// Each script of `package.json` and each job of a GitHub Actions workflow
/// is a node: it runs the files it names and calls the scripts it starts.
#[test]
fn npm() {
    check("npm");
}

/// Headings nest by level; a link points to a heading when its anchor
/// names one, else to the file.
#[test]
fn markdown() {
    check("markdown");
}

#[test]
fn a_query_finds_a_heading() {
    let (graph, _) = build(&samples().join("markdown")).expect("the sample builds");
    let answer = query(&graph, "how to install and set up", Options::default());
    let first = answer.found.first().map(|&i| graph.nodes[i].id.as_str());
    assert_eq!(first, Some("docs/guide.md#install--setup"));
}

#[test]
fn code_ranks_above_a_heading_with_the_same_word() {
    let (graph, _) = build(&samples().join("markdown")).expect("the sample builds");
    let answer = query(&graph, "run", Options::default());
    let first: Vec<&str> = answer
        .found
        .iter()
        .take(2)
        .map(|&i| graph.nodes[i].id.as_str())
        .collect();
    assert_eq!(first, ["src/lib.rs::run", "docs/README.md#run-the-sample"]);
}

/// A definition keeps the words of the comment right above it: a doc
/// comment, a plain one, a Python docstring; across an attribute or a
/// decorator, not across a blank line, never the module's own.
#[test]
fn comments() {
    check("comments");
}

#[test]
fn a_query_finds_a_definition_by_its_comment() {
    let (graph, _) = build(&samples().join("comments")).expect("the sample builds");
    for (question, want) in [
        ("oldest entry first", "src/lib.rs::Ledger::flush"),
        ("ключ по адресу клиента", "src/lib.rs::RATE_KEY"),
        ("message body", "py/mail.py::deliver"),
    ] {
        let answer = query(&graph, question, Options::default());
        let first = answer.found.first().map(|&i| graph.nodes[i].id.as_str());
        assert_eq!(first, Some(want), "{question}");
    }
}

/// A call is linked only to a definition in its own language: a Rust
/// `tx.commit()` never lands on a Go method, wherever it sits.
#[test]
fn mixed() {
    check("mixed");
}

#[test]
fn the_same_files_give_the_same_bytes() {
    for lang in [
        "rust",
        "go",
        "typescript",
        "javascript",
        "python",
        "markdown",
    ] {
        let root = samples().join(lang);
        let (a, _) = build(&root).expect("the sample builds");
        let (b, _) = build(&root).expect("the sample builds");
        assert!(a.edges.len() > 10, "{lang}: too little to compare");
        assert_eq!(a.to_json(), b.to_json(), "{lang}");
    }
}

#[test]
fn a_query_finds_the_named_definition_first() {
    let (graph, _) = build(&samples().join("rust")).expect("the sample builds");
    let answer = query(&graph, "how does Store save", Options::default());
    let first: Vec<&str> = answer
        .found
        .iter()
        .take(2)
        .map(|&i| graph.nodes[i].id.as_str())
        .collect();
    assert_eq!(first, ["src/store.rs::Store::save", "src/store.rs::Store"]);
}

#[test]
fn a_question_with_no_known_word_finds_nothing() {
    let (graph, _) = build(&samples().join("rust")).expect("the sample builds");
    let answer = query(&graph, "zebra quantum", Options::default());
    assert_eq!(answer.found, Vec::<usize>::new());
}
