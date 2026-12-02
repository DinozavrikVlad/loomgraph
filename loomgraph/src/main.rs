//! loomgraph: a graph of a codebase and its documents. The commands are not
//! written yet; until they are, the program answers only `--version` and
//! `--help`, and anything else is an error.

use std::process::ExitCode;

const HELP: &str = "\
loomgraph builds a graph of a codebase and its documents.

Usage: loomgraph [--version | --help]

No commands yet: the first release is in progress.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--version" | "-V"] => {
            println!("loomgraph {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [] | ["--help" | "-h"] => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        [other, ..] => {
            eprintln!("loomgraph: unknown argument {other:?}\n\n{HELP}");
            ExitCode::from(2)
        }
    }
}
