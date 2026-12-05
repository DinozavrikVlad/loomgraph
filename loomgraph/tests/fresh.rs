//! The graph builds itself: missing or stale, it is built before an
//! answer; unchanged, it is read as it is.

mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Barrier;
use std::thread;

use common::Scratch;

use loomgraph::build::build;
use loomgraph::fresh::{ensure, project, rebuild};
use loomgraph::graph::Graph;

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
fn a_rebuild_parses_only_the_files_that_changed_and_gives_what_a_full_build_gives() {
    let repo = Scratch::new();
    repo.save("src/lib.rs", "mod a;\nfn one() { a::two(); }\n", 1);
    repo.save("src/a.rs", "pub fn two() {}\n", 1);
    repo.save(
        "docs/plan.md",
        "# Plan\n\nSee `one` in [lib](../src/lib.rs).\n",
        1,
    );

    let first = rebuild(&repo.0).unwrap().summary;
    assert_eq!(first.parsed.values().sum::<usize>(), 3, "{first:?}");
    assert_eq!(first.kept, 0);

    repo.save(
        "src/a.rs",
        "pub fn two() { three(); }\npub fn three() {}\n",
        2,
    );
    let second = rebuild(&repo.0).unwrap();
    assert_eq!(
        second.summary.parsed.into_iter().collect::<Vec<_>>(),
        [("rust", 1)],
        "only the saved file is parsed again"
    );
    assert_eq!(second.summary.kept, 2);
    assert_eq!(
        second.graph.to_json(),
        build(&repo.0).unwrap().0.to_json(),
        "the graph is the one a build from nothing gives"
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

#[test]
fn builds_that_start_together_wait_for_each_other_and_only_one_builds() {
    let repo = Scratch::new();
    for i in 0..300 {
        repo.save(
            &format!("src/m{i}.rs"),
            &format!("pub fn f{i}() {{ g{i}(); }}\nfn g{i}() {{}}\n"),
            1,
        );
    }
    let start = Barrier::new(8);
    let built = thread::scope(|scope| {
        let builds: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    ensure(&repo.0).unwrap().1.is_some()
                })
            })
            .collect();
        builds
            .into_iter()
            .map(|b| b.join().unwrap())
            .filter(|&built| built)
            .count()
    });
    assert_eq!(built, 1, "the others took the graph the first one built");
}

fn query_in(dir: &Path, home: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_loomgraph"))
        .args(["query", "one"])
        .current_dir(dir)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .output()
        .unwrap()
}

#[test]
fn the_home_folder_is_never_built_on_its_own() {
    // A home folder under git, as a repository of settings makes it.
    let home = Scratch::new();
    home.save("notes/one.rs", "fn one() {}\n", 1);

    let out = query_in(&home.0.join("notes"), &home.0);
    assert!(!out.status.success(), "{out:?}");
    let told = String::from_utf8_lossy(&out.stderr);
    assert!(told.contains("home folder"), "{told}");
    assert!(
        !home.0.join("loomgraph-out").exists(),
        "built the home folder"
    );

    // A repository inside the home folder is a project as before.
    home.save("code/src/lib.rs", "fn one() {}\n", 2);
    fs::create_dir_all(home.0.join("code/.git")).unwrap();
    let out = query_in(&home.0.join("code/src"), &home.0);
    assert!(out.status.success(), "{out:?}");
    assert!(home.0.join("code/loomgraph-out/graph.json").is_file());
}

#[test]
fn building_a_folder_that_does_not_exist_fails_and_creates_nothing() {
    let dir = Scratch::new();
    let missing = dir.0.join("no/such");
    let out = Command::new(env!("CARGO_BIN_EXE_loomgraph"))
        .arg("build")
        .arg(&missing)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let told = String::from_utf8_lossy(&out.stderr);
    assert!(told.contains("no folder"), "{told}");
    assert!(!dir.0.join("no").exists(), "created the folder");
}

#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link_in_the_output_folder() {
    use std::os::unix::fs::symlink;

    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    let elsewhere = Scratch::new();
    let out = repo.0.join("loomgraph-out");
    let names = |dir: &Path| {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };

    // The output folder itself a link to another folder.
    symlink(&elsewhere.0, &out).unwrap();
    let err = rebuild(&repo.0).unwrap_err();
    assert!(err.contains("link"), "{err}");
    let err = ensure(&repo.0).unwrap_err();
    assert!(err.contains("link"), "{err}");
    assert_eq!(names(&elsewhere.0), [".git"], "wrote through the link");
    fs::remove_file(&out).unwrap();

    // Its lock a link to a file that doesn't exist yet.
    fs::create_dir(&out).unwrap();
    symlink(elsewhere.0.join("lock"), out.join("lock")).unwrap();
    let err = rebuild(&repo.0).unwrap_err();
    assert!(err.contains("link"), "{err}");
    assert_eq!(names(&elsewhere.0), [".git"], "wrote through the link");
    fs::remove_file(out.join("lock")).unwrap();

    // Its `.gitignore` and graph links to files elsewhere: those files stay
    // as they were.
    fs::remove_file(out.join(".gitignore")).unwrap();
    symlink(elsewhere.0.join("ignore"), out.join(".gitignore")).unwrap();
    fs::write(elsewhere.0.join("graph"), "kept\n").unwrap();
    symlink(elsewhere.0.join("graph"), out.join("graph.json")).unwrap();
    rebuild(&repo.0).unwrap();
    assert_eq!(names(&elsewhere.0), [".git", "graph"]);
    assert_eq!(
        fs::read_to_string(elsewhere.0.join("graph")).unwrap(),
        "kept\n"
    );
    assert!(
        !fs::symlink_metadata(out.join("graph.json"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "the graph is a file of its own"
    );
}

#[cfg(unix)]
#[test]
fn a_write_does_not_follow_a_link_at_its_partial_file() {
    use std::os::unix::fs::symlink;

    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    let elsewhere = Scratch::new();
    let out = repo.0.join("loomgraph-out");
    fs::create_dir(&out).unwrap();
    // A cloned repository can carry the names a write of this process
    // would take for its partial file.
    for turn in 0..2000 {
        let name = format!(".graph.json.{}.{turn}.partial", std::process::id());
        symlink(elsewhere.0.join(turn.to_string()), out.join(name)).unwrap();
    }
    rebuild(&repo.0).unwrap();
    assert_eq!(
        fs::read_dir(&elsewhere.0).unwrap().count(),
        1,
        "wrote through a link"
    );
    assert!(
        fs::symlink_metadata(out.join("graph.json"))
            .unwrap()
            .is_file()
    );
}

#[test]
fn a_file_the_build_does_not_read_counts_only_by_its_name() {
    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    repo.save("app.log", "started\n", 1);
    assert!(ensure(&repo.0).unwrap().1.is_some(), "no graph yet");

    repo.save("app.log", "started\nstopped\n", 2);
    assert!(ensure(&repo.0).unwrap().1.is_none(), "the log grew");

    repo.save("other.log", "", 3);
    assert!(ensure(&repo.0).unwrap().1.is_some(), "a file was added");
    fs::remove_file(repo.0.join("other.log")).unwrap();
    assert!(ensure(&repo.0).unwrap().1.is_some(), "a file was removed");

    repo.save("src/lib.rs", "fn two() {}\n", 4);
    assert!(ensure(&repo.0).unwrap().1.is_some(), "a source was saved");
}

#[test]
fn files_a_build_left_unread_are_told_and_shown_by_status() {
    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    repo.save("src/big.rs", &"// filler\n".repeat(120_000), 1);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_loomgraph"))
            .args(args)
            .current_dir(&repo.0)
            .output()
            .unwrap()
    };

    let first = run(&["query", "one"]);
    assert!(first.status.success(), "{first:?}");
    let told = String::from_utf8_lossy(&first.stderr);
    assert!(
        told.contains("1 file not read") && told.contains("loomgraph-out/unread lists them"),
        "{told}"
    );

    let status = run(&["status"]);
    assert!(status.status.success(), "{status:?}");
    let shown = String::from_utf8_lossy(&status.stdout);
    assert!(
        shown.contains("1 file") && shown.contains("src/big.rs"),
        "{shown}"
    );

    let again = run(&["query", "one"]);
    assert!(again.stderr.is_empty(), "built again: {again:?}");
}

#[cfg(unix)]
#[test]
fn files_of_the_output_folder_that_are_links_are_not_read() {
    use std::os::unix::fs::symlink;

    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    repo.save("src/a.rs", "fn two() {}\n", 1);
    let elsewhere = Scratch::new();
    let out = repo.0.join("loomgraph-out");
    // Moves `name` out of the output folder and leaves a link to it.
    let move_out = |name: &str| {
        fs::rename(out.join(name), elsewhere.0.join(name)).unwrap();
        symlink(elsewhere.0.join(name), out.join(name)).unwrap();
    };
    let regular = |name: &str| fs::symlink_metadata(out.join(name)).unwrap().is_file();
    rebuild(&repo.0).unwrap();

    move_out("stamp");
    assert!(
        ensure(&repo.0).unwrap().1.is_some(),
        "a linked stamp vouched for the graph"
    );
    assert!(regular("stamp"));

    move_out("graph.json");
    assert!(
        ensure(&repo.0).unwrap().1.is_some(),
        "a linked graph was taken"
    );
    assert!(regular("graph.json"));

    move_out("parsed.jsonl");
    repo.save("src/lib.rs", "fn three() {}\n", 2);
    let built = ensure(&repo.0).unwrap().1.expect("a file changed");
    assert_eq!(built.summary.kept, 0, "parses were taken through a link");
    assert!(regular("parsed.jsonl"));
}

/// A clone can carry files of any size in `loomgraph-out`: past its limit
/// a file is refused unread, not read whole. The files here are sparse.
#[test]
fn files_of_the_output_folder_past_their_limit_are_refused_unread() {
    let repo = Scratch::new();
    let out = repo.0.join("loomgraph-out");
    fs::create_dir_all(&out).unwrap();
    let huge = |name: &str| {
        let file = fs::File::create(out.join(name)).unwrap();
        file.set_len(1 << 30).unwrap();
    };

    huge("graph.json");
    let error = Graph::load(&out.join("graph.json")).unwrap_err();
    assert!(error.contains("over 512 MiB"), "{error}");

    huge("about.json");
    let error = loomgraph::about::Store::read(&repo.0).unwrap_err();
    assert!(error.contains("over 64 MiB"), "{error}");
}
