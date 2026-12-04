//! A long chain of calls, `a.b().b().b()…`, as a generated file can hold:
//! its parse takes time that grows about linearly with the chain, and the
//! parse reads back from the cache, whose JSON reader stops at 128 levels.

use std::time::{Duration, Instant};

use loomgraph::extract::{FileFacts, extract};
use loomgraph::lang::Lang;

#[test]
fn a_long_chain_of_calls_parses_fast_and_reads_back() {
    let code = format!("const x = a{};\n", ".b()".repeat(20_000));
    let started = Instant::now();
    let facts = extract(Lang::TypeScript, &code);
    let took = started.elapsed();
    assert_eq!(facts.calls.len(), 20_000);
    assert!(took < Duration::from_secs(5), "parsed in {took:?}");
    let json = serde_json::to_string(&facts).expect("the parse is written");
    serde_json::from_str::<FileFacts>(&json).expect("the parse reads back");
}
