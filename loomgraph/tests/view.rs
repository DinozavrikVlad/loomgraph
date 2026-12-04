//! `loomgraph view`: the page is written next to the graph.

mod common;

use std::fs;
use std::process::Command;

use common::Scratch;

#[cfg(unix)]
#[test]
fn the_page_is_not_written_through_a_link_at_its_name() {
    use std::os::unix::fs::symlink;

    let repo = Scratch::new();
    repo.save("src/lib.rs", "fn one() {}\n", 1);
    let elsewhere = Scratch::new();
    let target = elsewhere.0.join("page");
    fs::write(&target, "kept\n").unwrap();
    let out = repo.0.join("loomgraph-out");
    fs::create_dir(&out).unwrap();
    // A cloned repository can carry the page's name as a link to anywhere.
    symlink(&target, out.join("graph.html")).unwrap();

    let run = Command::new(env!("CARGO_BIN_EXE_loomgraph"))
        .arg("view")
        .current_dir(&repo.0)
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    assert!(
        fs::read_to_string(&target).unwrap() == "kept\n",
        "wrote through the link"
    );
    let page = out.join("graph.html");
    assert!(
        fs::symlink_metadata(&page).unwrap().is_file(),
        "the page is a file of its own"
    );
    assert!(
        fs::read_to_string(&page)
            .unwrap()
            .starts_with("<!DOCTYPE html>")
    );
}
