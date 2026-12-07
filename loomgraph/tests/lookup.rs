//! `explain` and `path` on the Rust sample, whose graph is in
//! `tests/samples/rust.graph`.

mod common;

use std::path::Path;
use std::process::{Command, Output};

use common::Scratch;
use loomgraph::build::build;
use loomgraph::graph::Graph;
use loomgraph::lookup::{Found, explain, find, path};

fn sample() -> Graph {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/rust");
    build(&root).expect("the sample builds").0
}

fn id(graph: &Graph, found: &Found) -> String {
    match found {
        Found::One(i) => graph.nodes[*i].id.clone(),
        other => panic!("expected one node, got {other:?}"),
    }
}

#[test]
fn a_node_is_found_by_id_label_end_of_id_or_dotted_name() {
    let graph = sample();
    for name in [
        "src/store.rs::Store::save",
        "Store::save",
        "store.rs::Store::save",
        "Store.save",
        "store::save",
        "save()",
    ] {
        assert_eq!(
            id(&graph, &find(&graph, name)),
            "src/store.rs::Store::save",
            "{name}"
        );
    }
    assert_eq!(id(&graph, &find(&graph, "util.rs")), "src/util.rs");
    // Qualified by the file, as Rust and Go code name it from elsewhere
    for name in ["util::clean", "util.clean", "src::util::clean"] {
        assert_eq!(
            id(&graph, &find(&graph, name)),
            "src/util.rs::clean",
            "{name}"
        );
    }
}

#[test]
fn a_name_that_fits_several_nodes_is_ambiguous() {
    let graph = sample();
    let Found::Many(nodes) = find(&graph, "name") else {
        panic!("`name` is a method of both Named and Store");
    };
    let ids: Vec<&str> = nodes.iter().map(|&i| graph.nodes[i].id.as_str()).collect();
    assert_eq!(ids, ["src/lib.rs::Named::name", "src/lib.rs::Store::name"]);
}

#[test]
fn an_unknown_name_offers_close_ones() {
    let graph = sample();
    let Found::None(close) = find(&graph, "Store save") else {
        panic!("no node is named `Store save`");
    };
    assert_eq!(graph.nodes[close[0]].id, "src/store.rs::Store::save");
    assert_eq!(find(&graph, "zebra"), Found::None(vec![]));
}

#[test]
fn explain_lists_every_edge_by_kind() {
    let graph = sample();
    let Found::One(at) = find(&graph, "Store::save") else {
        panic!("Store::save is one node");
    };
    let got: Vec<(String, Vec<&str>)> = explain(&graph, at)
        .into_iter()
        .map(|(title, links)| {
            let ids = links
                .iter()
                .map(|l| graph.nodes[l.other].id.as_str())
                .collect();
            (title, ids)
        })
        .collect();
    let want = [
        ("Contained in", vec!["src/store.rs::Store"]),
        ("Calls", vec!["src/store.rs::Store::write"]),
        (
            "Called by",
            vec![
                "src/lib.rs::open",
                "src/store.rs::tests::saves",
                "tests/smoke.rs::in_macros",
            ],
        ),
    ];
    assert_eq!(
        got,
        want.map(|(t, ids)| (t.to_owned(), ids)).to_vec(),
        "groups in order, each sorted by id"
    );
}

fn route(graph: &Graph, from: &str, to: &str) -> (Vec<String>, bool) {
    let (Found::One(a), Found::One(b)) = (find(graph, from), find(graph, to)) else {
        panic!("both ends are one node");
    };
    let route = path(graph, a, b).expect("a path");
    let steps = route
        .steps
        .iter()
        .map(|s| {
            let arrow = match (s.edge, s.forward) {
                (None, _) => String::new(),
                (Some(e), true) => format!("--{}--> ", e.relation),
                (Some(e), false) => format!("<--{}-- ", e.relation),
            };
            arrow + &graph.nodes[s.node].id
        })
        .collect();
    (steps, route.follows_direction)
}

#[test]
fn a_path_follows_calls() {
    let graph = sample();
    assert_eq!(
        route(&graph, "open", "Store::write"),
        (
            vec![
                "src/lib.rs::open".to_owned(),
                "--calls--> src/store.rs::Store::save".to_owned(),
                "--calls--> src/store.rs::Store::write".to_owned(),
            ],
            true
        )
    );
}

#[test]
fn a_path_against_the_edges_is_said_so() {
    let graph = sample();
    // Nothing leaves an outside module, so only a path that ignores
    // direction reaches it.
    assert_eq!(
        route(&graph, "serde_json", "Store"),
        (
            vec![
                "module:rust:serde_json".to_owned(),
                "<--imports-- src/store.rs".to_owned(),
                "--contains--> src/store.rs::Store".to_owned(),
            ],
            false
        )
    );
}

#[test]
fn a_path_never_passes_through_an_outside_module() {
    let mut graph = sample();
    // util.rs now imports serde_json too, but that doesn't connect it to
    // store.rs.
    graph.edges.push(loomgraph::graph::Edge {
        source: "src/util.rs".to_owned(),
        target: "module:rust:serde_json".to_owned(),
        relation: "imports".to_owned(),
        file: "src/util.rs".to_owned(),
        line: 1,
        via: None,
    });
    graph.normalize();
    let (steps, _) = route(&graph, "util.rs", "store.rs");
    assert!(
        !steps.iter().any(|s| s.contains("serde_json")),
        "{steps:#?}"
    );
}

/// A heading is found by its text, in any case, or by its file and anchor,
/// and `explain` shows the links to it.
#[test]
fn a_heading_is_found_and_explained() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/markdown");
    let graph = build(&root).expect("the sample builds").0;
    for name in [
        "Install & setup",
        "install & SETUP",
        "guide.md#install--setup",
    ] {
        assert_eq!(
            id(&graph, &find(&graph, name)),
            "docs/guide.md#install--setup",
            "{name}"
        );
    }
    let Found::One(at) = find(&graph, "Install & setup") else {
        unreachable!("found above");
    };
    let groups: Vec<(String, Vec<&str>)> = explain(&graph, at)
        .into_iter()
        .map(|(title, links)| {
            let ids = links
                .iter()
                .map(|l| graph.nodes[l.other].id.as_str())
                .collect();
            (title, ids)
        })
        .collect();
    assert_eq!(
        groups,
        [
            ("Contained in".to_owned(), vec!["docs/guide.md#guide"]),
            (
                "Links to".to_owned(),
                vec!["docs/guide.md", "docs/my notes.md"]
            ),
            ("Linked from".to_owned(), vec!["README.md"]),
        ]
    );
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_loomgraph"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

#[test]
fn an_answer_with_nothing_in_it_has_an_exit_status_of_its_own() {
    let dir = Scratch::new();
    dir.save("src/a.rs", "fn alpha() {}\n", 1);
    dir.save("src/b.rs", "fn beta() {}\n", 1);

    for json in [false, true] {
        let flag: &[&str] = if json { &["--json"] } else { &[] };
        let out = run_in(&dir.0, &[&["query", "zebra quokka"], flag].concat());
        assert_eq!(out.status.code(), Some(4), "{out:?}");
        assert!(!out.stdout.is_empty(), "the answer still says so: {out:?}");

        let out = run_in(&dir.0, &[&["path", "alpha", "beta"], flag].concat());
        assert_eq!(out.status.code(), Some(5), "{out:?}");
        assert!(!out.stdout.is_empty(), "the answer still says so: {out:?}");
    }

    // An answer keeps 0.
    let out = run_in(&dir.0, &["query", "alpha"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
}

/// `explain` shows the first sentence of the comment above a definition,
/// or of a Python docstring, in the order it is written.
#[test]
fn explain_shows_the_first_sentence_of_the_doc_comment() {
    let dir = Scratch::new();
    dir.save(
        "store.py",
        "def write_row(row):\n    \"\"\"Insert one row into the ledger table.\n\n    Returns its id.\n    \"\"\"\n    return 1\n",
        0,
    );
    dir.save(
        "lib.rs",
        "/// Opens the store at `path`, creating it\n/// when it is missing. Fails on a link.\n///\n/// # Errors\npub fn open(path: &str) {}\n",
        0,
    );
    dir.save(
        "util.ts",
        "/**\n * Formats a price in cents.\n */\nexport function price(cents: number) {\n  return cents;\n}\n",
        0,
    );
    dir.save("plain.py", "def bare():\n    pass\n", 0);
    let (graph, _) = build(&dir.0).expect("the folder builds");
    let show = |name: &str| {
        loomgraph::answer::explain(&graph, name, 2000, "graph.json", false)
            .unwrap_or_else(|_| panic!("{name} is one node"))
    };
    assert!(show("write_row").contains("\n  Insert one row into the ledger table.\n"));
    assert!(
        show("open").contains("\n  Opens the store at `path`, creating it when it is missing.\n")
    );
    assert!(show("price").contains("\n  Formats a price in cents.\n"));
    let bare = show("bare");
    let node = bare
        .lines()
        .position(|l| l.starts_with("NODE "))
        .expect("a NODE line");
    assert!(
        !bare
            .lines()
            .nth(node + 1)
            .unwrap_or_default()
            .starts_with("  ")
    );
}
