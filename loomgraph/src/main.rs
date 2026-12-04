use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand};
use loomgraph::answer;
use loomgraph::build::build;
use loomgraph::fresh;
use loomgraph::graph::Graph;
use loomgraph::query::Options;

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
    /// Build the graph of a folder into loomgraph-out/graph.json; the other
    /// commands build it themselves in a git repository
    Build {
        /// The folder to read
        #[arg(default_value = ".")]
        root: PathBuf,
    },
    /// Show the nodes and edges that answer a question
    Query {
        /// The question, with the names it is about spelled as in the code
        question: String,
        /// The graph to read [default: the graph of the project here, built
        /// first when it is missing or older than the files]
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
        /// The graph to read [default: the graph of the project here, built
        /// first when it is missing or older than the files]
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
        /// The graph to read [default: the graph of the project here, built
        /// first when it is missing or older than the files]
        #[arg(long)]
        graph: Option<PathBuf>,
    },
    /// Show the shortest chain of edges from one node to another
    Path {
        /// The node to start from, named as for `explain`
        from: String,
        /// The node to reach
        to: String,
        /// The graph to read [default: the graph of the project here, built
        /// first when it is missing or older than the files]
        #[arg(long)]
        graph: Option<PathBuf>,
        /// Print the path as JSON
        #[arg(long)]
        json: bool,
    },
    /// Serve query, explain and path as MCP tools on stdin and stdout, for
    /// agents that take tools that way
    Mcp,
    /// Connect loomgraph to the agents on this machine: the plugin for
    /// Claude Code, the MCP server for Codex, Gemini CLI and Cursor
    Install,
    /// Disconnect loomgraph from the agents on this machine
    Uninstall,
    /// What the Claude Code plugin runs on its events; reads the event's
    /// JSON on stdin
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
}

#[derive(Subcommand)]
enum HookEvent {
    /// Tell the agent about the graph when a session starts in a project
    SessionStart,
    /// Bring the graph of the session's project up to date
    Refresh,
    /// Tell the agent about the graph the first time it searches the code
    PreToolUse,
}

/// Why a command gave no answer; each has its exit status.
enum Failure {
    Error(String),
    Lookup(answer::Failure),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure::Error(message)
    }
}

impl From<answer::Failure> for Failure {
    fn from(failure: answer::Failure) -> Self {
        Failure::Lookup(failure)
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
        Command::Mcp => run_mcp().map_err(Failure::from),
        Command::Install => run_install(true),
        Command::Uninstall => run_install(false),
        Command::Hook { event } => {
            run_hook(&event);
            Ok(())
        }
    };
    let (message, code) = match result {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Failure::Error(m)) => (m, 1),
        Err(Failure::Lookup(answer::Failure::Ambiguous(m))) => (m, 3),
        Err(Failure::Lookup(answer::Failure::Missing(m))) => (m, 4),
    };
    eprintln!("loomgraph: {message}");
    ExitCode::from(code)
}

fn run_build(root: &Path) -> Result<(), String> {
    let started = Instant::now();
    // Taken before the files are read: one saved during the build makes
    // the next query build again rather than trust a graph without it.
    let stamp = fresh::stamp(root)?;
    let (graph, summary) = build(root)?;
    let path = fresh::write(root, &graph, &stamp)?;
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
    let (path, built) = locate(graph)?;
    let loaded = match built {
        Some(graph) => graph,
        None => Graph::load(&path)?,
    };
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

/// The graph named by `--graph`, else the one of the project here, built
/// first when it is missing or stale; the graph itself when it was built
/// now. A build is told on stderr, so stdout stays the answer.
fn locate(graph: Option<PathBuf>) -> Result<(PathBuf, Option<Graph>), String> {
    if let Some(path) = graph {
        return Ok((path, None));
    }
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = fresh::project(&here)?;
    let (path, built) = fresh::ensure(&root)?;
    Ok((
        path,
        built.map(|b| {
            eprintln!(
                "loomgraph: built the graph of {}: {} nodes, {} edges in {:.1}s",
                root.display(),
                b.graph.nodes.len(),
                b.graph.edges.len(),
                b.seconds
            );
            b.graph
        }),
    ))
}

/// The graph named by `--graph` or the project's, and how to show its path.
fn open(graph: Option<PathBuf>) -> Result<(Graph, String), String> {
    let (path, built) = locate(graph)?;
    let loaded = match built {
        Some(graph) => graph,
        None => Graph::load(&path)?,
    };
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
    print!("{}", answer::ask(&graph, question, options, &shown, json));
    Ok(())
}

fn run_explain(
    name: &str,
    graph: Option<PathBuf>,
    budget: usize,
    json: bool,
) -> Result<(), Failure> {
    let (graph, shown) = open(graph)?;
    print!("{}", answer::explain(&graph, name, budget, &shown, json)?);
    Ok(())
}

fn run_path(from: &str, to: &str, graph: Option<PathBuf>, json: bool) -> Result<(), Failure> {
    let (graph, shown) = open(graph)?;
    print!("{}", answer::route(&graph, from, to, &shown, json)?);
    Ok(())
}

fn run_mcp() -> Result<(), String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    loomgraph::mcp::serve(std::io::stdin().lock(), std::io::stdout().lock(), &here)
        .map_err(|e| format!("can't answer: {e}"))
}

/// A hook never fails the agent's step: what goes wrong is said on stderr.
fn run_hook(event: &HookEvent) {
    let input = std::io::stdin().lock();
    match event {
        HookEvent::SessionStart => {
            if let Some(answer) = loomgraph::hook::session_start(input) {
                println!("{answer}");
            }
        }
        HookEvent::Refresh => loomgraph::hook::refresh(input),
        HookEvent::PreToolUse => {
            let told = loomgraph::hook::marks()
                .and_then(|marks| loomgraph::hook::pre_tool_use(input, &marks));
            if let Some(answer) = told {
                println!("{answer}");
            }
        }
    }
}

fn run_install(install: bool) -> Result<(), Failure> {
    let report = if install {
        let exe = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map_err(|e| format!("can't tell where loomgraph is: {e}"))?;
        loomgraph::install::install(&exe)
    } else {
        loomgraph::install::uninstall()
    };
    print!("{}", report.text);
    if report.failed {
        return Err(Failure::Error("not every agent was done".into()));
    }
    Ok(())
}
