//! A long chain of calls, `a.b().b().b()…`, as a generated file can hold.
//! Each call's receiver is the call before it; carried all the way, the
//! parse grows with the square of the chain and nests past the 128 levels
//! the cache's JSON reader takes, so the file would be parsed again on
//! every build.

use loomgraph::extract::{FileFacts, extract};
use loomgraph::lang::Lang;

#[test]
fn a_long_chain_of_calls_reads_back_from_the_cache() {
    let code = format!("const x = a{};\n", ".b()".repeat(1_000));
    let facts = extract(Lang::TypeScript, &code);
    assert_eq!(facts.calls.len(), 1_000);
    let json = serde_json::to_string(&facts).expect("the parse is written");
    assert!(json.len() < 1 << 20, "the parse takes {} bytes", json.len());
    serde_json::from_str::<FileFacts>(&json).expect("the parse reads back");
}

/// Each call waits for its name past the calls inside it, and the call at
/// the bottom looks up `a` from 40,000 levels down: read in one pass of
/// the query, or with a walk up the tree that starts at the root each
/// step, the chain takes the square of its length, minutes for this one.
#[test]
fn a_chain_of_20000_calls_is_read_in_a_minute() {
    let code = format!(
        "const a = new A();\nconst x = a{};\n",
        ".b()".repeat(20_000)
    );
    let (sent, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(
            extract(Lang::TypeScript, &code)
                .calls
                .iter()
                .filter(|c| c.name == "b")
                .count(),
        );
    });
    let calls = read
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("the chain is read within a minute");
    assert_eq!(calls, 20_000);
}
