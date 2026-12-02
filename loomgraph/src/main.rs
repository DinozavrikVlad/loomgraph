use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand};
use loomgraph::build::{OUT_DIR, build};
use loomgraph::graph::Graph;
use loomgraph::query::{Options, query, render, render_json};

/// loomgraph builds a graph of a codebase and its documents.
#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build the graph of a folder into loomgraph-out/graph.json
    Build {
        /// The folder to read
        #[arg(default_value = ".")]
        root: PathBuf,
    },
    /// Show the nodes and edges that answer a question
    Query {
        /// The question, with the names it is about spelled as in the code
        question: String,
        /// The graph to read [default: loomgraph-out/graph.json here or in a
        /// folder above]
        #[arg(long)]
        graph: Option<PathBuf>,
        /// How many steps to walk from the matching nodes
        #[arg(long, default_value_t = Options::default().depth)]
        depth: usize,
        /// About how many tokens the answer may take
        #[arg(long, default_value_t = Options::default().budget)]
        budget: usize,
        /// Print the whole answer as JSON, with no budget
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Build { root } => run_build(&root),
        Command::Query {
            question,
            graph,
            depth,
            budget,
            json,
        } => run_query(&question, graph, Options { depth, budget }, json),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("loomgraph: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run_build(root: &Path) -> Result<(), String> {
    let started = Instant::now();
    let (graph, summary) = build(root)?;
    let out = root.join(OUT_DIR);
    std::fs::create_dir_all(&out).map_err(|e| format!("can't create {}: {e}", out.display()))?;
    let path = out.join("graph.json");
    // Written next to the graph and renamed over it, so a reader never sees
    // half a file.
    let partial = out.join("graph.json.partial");
    std::fs::write(&partial, graph.to_json())
        .and_then(|()| std::fs::rename(&partial, &path))
        .map_err(|e| format!("can't write {}: {e}", path.display()))?;
    let parsed: Vec<String> = summary
        .parsed
        .iter()
        .map(|(lang, n)| format!("{lang} {n}"))
        .collect();
    println!(
        "{} files, parsed: {}. {} nodes, {} edges in {:.1}s: {}",
        summary.files,
        if parsed.is_empty() {
            "none".to_owned()
        } else {
            parsed.join(", ")
        },
        graph.nodes.len(),
        graph.edges.len(),
        started.elapsed().as_secs_f64(),
        path.display()
    );
    if !summary.skipped.is_empty() {
        println!(
            "Not parsed, over 1 MiB or not UTF-8: {}",
            summary.skipped.join(", ")
        );
    }
    Ok(())
}

/// `loomgraph-out/graph.json` in the current folder or the nearest one above.
fn find_graph() -> Result<PathBuf, String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    here.ancestors()
        .map(|dir| dir.join(OUT_DIR).join("graph.json"))
        .find(|p| p.is_file())
        .ok_or_else(|| {
            format!("no {OUT_DIR}/graph.json here or above: run `loomgraph build` first")
        })
}

fn run_query(
    question: &str,
    graph: Option<PathBuf>,
    options: Options,
    json: bool,
) -> Result<(), String> {
    let path = match graph {
        Some(p) => p,
        None => find_graph()?,
    };
    let graph = Graph::load(&path)?;
    let answer = query(&graph, question, options);
    let here = std::env::current_dir().unwrap_or_default();
    let shown = path.strip_prefix(&here).unwrap_or(&path);
    if json {
        print!("{}", render_json(&graph, &answer));
    } else {
        print!(
            "{}",
            render(
                &graph,
                &answer,
                &shown.display().to_string(),
                options.budget
            )
        );
    }
    Ok(())
}
