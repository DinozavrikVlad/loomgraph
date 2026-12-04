//! What the walk of a tree can't take is left out and named, and the rest
//! of the tree is built.

mod common;

use common::Scratch;

use loomgraph::graph::Graph;

fn labels(graph: &Graph) -> Vec<&str> {
    graph
        .nodes
        .iter()
        .filter(|n| n.kind == "function")
        .map(|n| n.label.as_str())
        .collect()
}

#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_opened_is_left_out_and_named() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use loomgraph::fresh::ensure;

    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    repo.save("data/store.rs", "fn hidden() {}\n", 1);
    let data = repo.0.join("data");
    fs::set_permissions(&data, fs::Permissions::from_mode(0o000)).unwrap();
    // The superuser opens every folder: there is nothing to test.
    let opened = fs::read_dir(&data).is_ok();
    let first = ensure(&repo.0);
    let second = ensure(&repo.0);
    fs::set_permissions(&data, fs::Permissions::from_mode(0o755)).unwrap();
    if opened {
        return;
    }

    let built = first.unwrap().1.expect("no graph yet");
    assert_eq!(built.summary.skipped, ["data/"]);
    assert_eq!(built.summary.files, 1);
    assert_eq!(labels(&built.graph), ["one"]);
    assert!(second.unwrap().1.is_none(), "nothing changed");
}

// Linux only: macOS and Windows keep no name that is not UTF-8.
#[cfg(target_os = "linux")]
#[test]
fn a_file_whose_name_is_not_utf8_is_left_out_and_named() {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;

    use loomgraph::build::build;

    let repo = Scratch::new();
    // The name a lossy reading of the other one gives.
    repo.save("bad\u{FFFD}.rs", "fn other() {}\n", 1);
    fs::write(
        repo.0.join(OsStr::from_bytes(b"bad\xff.rs")),
        "fn bad() {}\n",
    )
    .unwrap();

    let (graph, summary) = build(&repo.0).unwrap();
    assert_eq!(summary.files, 1, "{summary:?}");
    assert_eq!(summary.skipped, ["bad\u{FFFD}.rs"]);
    assert_eq!(labels(&graph), ["other"]);
}
