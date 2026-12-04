//! The graph builds itself: missing or stale, it is built before an
//! answer; unchanged, it is read as it is.

use std::fs::{self, File};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use loomgraph::fresh::{ensure, project};
use loomgraph::graph::Graph;

/// A folder of its own under the system's temporary one, removed when the
/// test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "loomgraph-fresh-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git")).unwrap();
        Scratch(dir)
    }

    /// Writes `text` with a time of change of its own, so that a file system
    /// with coarse times still tells the two saves apart.
    fn save(&self, path: &str, text: &str, second: u64) {
        let full = self.0.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(&full, text).unwrap();
        File::options()
            .write(true)
            .open(&full)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + second))
            .unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn labels(graph: &Graph) -> Vec<&str> {
    graph
        .nodes
        .iter()
        .filter(|n| n.kind == "function")
        .map(|n| n.label.as_str())
        .collect()
}

#[test]
fn a_graph_is_built_when_missing_kept_while_fresh_and_rebuilt_after_a_change() {
    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);

    let (path, built) = ensure(&repo.0).unwrap();
    assert_eq!(labels(&built.expect("no graph yet").graph), ["one"]);
    assert_eq!(path, repo.0.join("loomgraph-out/graph.json"));
    assert_eq!(
        fs::read_to_string(repo.0.join("loomgraph-out/.gitignore")).unwrap(),
        "*\n",
        "git leaves the graph out"
    );

    assert!(ensure(&repo.0).unwrap().1.is_none(), "nothing changed");

    repo.save("src/lib.rs", "fn two() {}\n", 2);
    let built = ensure(&repo.0).unwrap().1.expect("a file changed");
    assert_eq!(labels(&built.graph), ["two"]);
    assert_eq!(
        labels(&Graph::load(&path).unwrap()),
        ["two"],
        "and was written"
    );

    repo.save("src/more.rs", "fn three() {}\n", 3);
    let built = ensure(&repo.0).unwrap().1.expect("a file was added");
    assert_eq!(labels(&built.graph), ["two", "three"]);

    fs::remove_file(repo.0.join("src/more.rs")).unwrap();
    let built = ensure(&repo.0).unwrap().1.expect("a file was removed");
    assert_eq!(labels(&built.graph), ["two"]);

    fs::remove_file(&path).unwrap();
    assert!(
        ensure(&repo.0).unwrap().1.is_some(),
        "the graph was removed"
    );
}

#[test]
fn the_project_is_the_nearest_folder_with_a_graph_or_a_git_repository() {
    let repo = Scratch::new();
    repo.save("app/src/main.rs", "fn main() {}\n", 1);
    let root = repo.0.as_path();
    assert_eq!(project(&root.join("app/src")).unwrap(), root);

    // A graph built for a folder of the repository is that folder's.
    fs::create_dir_all(root.join("app/loomgraph-out")).unwrap();
    fs::write(root.join("app/loomgraph-out/graph.json"), "{}").unwrap();
    assert_eq!(project(&root.join("app/src")).unwrap(), root.join("app"));

    // A repository inside another, a worktree or a submodule, is its own.
    fs::create_dir_all(root.join("app/src/inner")).unwrap();
    fs::write(root.join("app/src/inner/.git"), "gitdir: elsewhere\n").unwrap();
    assert_eq!(
        project(&root.join("app/src/inner")).unwrap(),
        root.join("app/src/inner")
    );
}

#[test]
fn outside_a_repository_nothing_is_built() {
    let dir = Scratch::new();
    fs::remove_dir(dir.0.join(".git")).unwrap();
    let err = project(&dir.0).unwrap_err();
    assert!(err.contains("loomgraph build <folder>"), "{err}");
}

#[test]
fn query_builds_the_graph_of_the_repository_it_runs_in() {
    let repo = Scratch::new();
    repo.save(
        "src/store.rs",
        "pub fn save() { check(); }\nfn check() {}\n",
        1,
    );
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_loomgraph"))
            .args(["query", "save"])
            .current_dir(repo.0.join("src"))
            .output()
            .unwrap()
    };

    let first = run();
    assert!(first.status.success(), "{first:?}");
    let told = String::from_utf8_lossy(&first.stderr);
    assert!(told.contains("built the graph of"), "{told}");
    assert!(String::from_utf8_lossy(&first.stdout).contains("check"));

    let second = run();
    assert!(second.status.success(), "{second:?}");
    assert!(second.stderr.is_empty(), "built again: {second:?}");
}
