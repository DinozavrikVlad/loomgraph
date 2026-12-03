use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand};
use loomgraph::build::{OUT_DIR, build};
use loomgraph::graph::Graph;
use loomgraph::lookup::{
    Found, describe, find, path, render_explain, render_explain_json, render_path, render_path_json,
};
use loomgraph::query::{Options, query, render, render_json};

/// loomgraph builds a graph of a codebase and its documents.
#[derive(Parser)]
#[command(
    version,
    about,
    long_about = None,
    after_help = "Exit status: 0 with an answer, 1 on an error, 3 when a name fits several nodes, 4 when it fits none."
)]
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
    /// Show a node, where it is defined and every edge it has
    Explain {
        /// The node: its id, its name as in the code (`Store::save`,
        /// `save`, `usn.Rate`) or a file's path
        name: String,
        /// The graph to read [default: loomgraph-out/graph.json here or in a
        /// folder above]
        #[arg(long)]
        graph: Option<PathBuf>,
        /// About how many tokens the answer may take
        #[arg(long, default_value_t = Options::default().budget)]
        budget: usize,
        /// Print every edge as JSON, with no budget
        #[arg(long)]
        json: bool,
    },
    /// Write the graph as one HTML page that opens offline, next to the
    /// graph: loomgraph-out/graph.html
    View {
        /// The graph to read [default: loomgraph-out/graph.json here or in a
        /// folder above]
        #[arg(long)]
        graph: Option<PathBuf>,
    },
    /// Show the shortest chain of edges from one node to another
    Path {
        /// The node to start from, named as for `explain`
        from: String,
        /// The node to reach
        to: String,
        /// The graph to read [default: loomgraph-out/graph.json here or in a
        /// folder above]
        #[arg(long)]
        graph: Option<PathBuf>,
        /// Print the path as JSON
        #[arg(long)]
        json: bool,
    },
}

/// Why a command gave no answer; each has its exit status.
enum Failure {
    Error(String),
    Ambiguous(String),
    Missing(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Error(message)
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Build { root } => run_build(&root).map_err(Failure::from),
        Command::Query {
            question,
            graph,
            depth,
            budget,
            json,
        } => run_query(&question, graph, Options { depth, budget }, json).map_err(Failure::from),
        Command::Explain {
            name,
            graph,
            budget,
            json,
        } => run_explain(&name, graph, budget, json),
        Command::View { graph } => run_view(graph).map_err(Failure::from),
        Command::Path {
            from,
            to,
            graph,
            json,
        } => run_path(&from, &to, graph, json),
    };
    let (message, code) = match result {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Failure::Error(m)) => (m, 1),
        Err(Failure::Ambiguous(m)) => (m, 3),
        Err(Failure::Missing(m)) => (m, 4),
    };
    eprintln!("loomgraph: {message}");
    ExitCode::from(code)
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

fn run_view(graph: Option<PathBuf>) -> Result<(), String> {
    let path = match graph {
        Some(p) => p,
        None => find_graph()?,
    };
    let loaded = Graph::load(&path)?;
    let path = std::path::absolute(&path).unwrap_or(path);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    // The project's folder: the one that holds loomgraph-out/.
    let project = dir
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| "graph".to_owned(), |n| n.to_string_lossy().into_owned());
    let out = dir.join("graph.html");
    std::fs::write(&out, loomgraph::view::page(&loaded, &project))
        .map_err(|e| format!("can't write {}: {e}", out.display()))?;
    println!("{}", out.display());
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

/// The graph named by `--graph` or found from here, and how to show its path.
fn open(graph: Option<PathBuf>) -> Result<(Graph, String), String> {
    let path = match graph {
        Some(p) => p,
        None => find_graph()?,
    };
    let loaded = Graph::load(&path)?;
    let here = std::env::current_dir().unwrap_or_default();
    let shown = path.strip_prefix(&here).unwrap_or(&path);
    Ok((loaded, shown.display().to_string()))
}

fn run_query(
    question: &str,
    graph: Option<PathBuf>,
    options: Options,
    json: bool,
) -> Result<(), String> {
    let (graph, shown) = open(graph)?;
    let answer = query(&graph, question, options);
    if json {
        print!("{}", render_json(&graph, &answer));
    } else {
        print!("{}", render(&graph, &answer, &shown, options.budget));
    }
    Ok(())
}

/// The one node `name` points at, or why there isn't one.
fn one(graph: &Graph, name: &str) -> Result<usize, Failure> {
    let listing = |nodes: &[usize]| -> String {
        let mut text = String::new();
        for &i in nodes.iter().take(20) {
            text.push_str("\n  ");
            text.push_str(&describe(&graph.nodes[i]));
        }
        if nodes.len() > 20 {
            let _ = write!(text, "\n  ... and {} more", nodes.len() - 20);
        }
        text
    };
    match find(graph, name) {
        Found::One(i) => Ok(i),
        Found::Many(nodes) => Err(Failure::Ambiguous(format!(
            "`{name}` fits {} nodes; name one by its id or a longer end of it:{}",
            nodes.len(),
            listing(&nodes)
        ))),
        Found::None(close) if close.is_empty() => {
            Err(Failure::Missing(format!("no node is named `{name}`")))
        }
        Found::None(close) => Err(Failure::Missing(format!(
            "no node is named `{name}`. Close names:{}",
            listing(&close)
        ))),
    }
}

fn run_explain(
    name: &str,
    graph: Option<PathBuf>,
    budget: usize,
    json: bool,
) -> Result<(), Failure> {
    let (graph, shown) = open(graph)?;
    let at = one(&graph, name)?;
    if json {
        print!("{}", render_explain_json(&graph, at));
    } else {
        print!("{}", render_explain(&graph, at, &shown, budget));
    }
    Ok(())
}

fn run_path(from: &str, to: &str, graph: Option<PathBuf>, json: bool) -> Result<(), Failure> {
    let (graph, shown) = open(graph)?;
    let (a, b) = (one(&graph, from)?, one(&graph, to)?);
    if a == b {
        return Err(Failure::Ambiguous(format!(
            "`{from}` and `{to}` both name {}; name two different nodes",
            graph.nodes[a].id
        )));
    }
    let route = path(&graph, a, b);
    if json {
        print!("{}", render_path_json(&graph, route.as_ref()));
    } else {
        print!(
            "{}",
            render_path(&graph, route.as_ref(), (from, to), &shown)
        );
    }
    Ok(())
}
