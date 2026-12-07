#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use loomgraph::about;
use loomgraph::answer;
use loomgraph::fresh;
use loomgraph::graph::Graph;
use loomgraph::query::Options;

/// The release builds for Linux are static, with musl, whose own allocator
/// makes a build of the graph twice as long.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// loomgraph builds a graph of a codebase and its documents.
#[derive(Parser)]
#[command(
    version,
    about,
    long_about = None,
    after_help = "Exit status: 0 when the command ran; 1 on an error; 2 on wrong arguments; 3 when a name fits several nodes or both names of `path` are one node; 4 when a name fits none or a question matches nothing; 5 when `path` finds no path."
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
        /// `save`, `tax.Rate`) or a file's path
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
    /// Ask a model which files and definitions each section of the
    /// documents is about, and add those links to the graph. Only sections
    /// with no answer yet, or whose answer names something that is gone, are
    /// asked; Claude Code asks, signed in as you are
    LinkDocs {
        /// The model Claude Code asks
        #[arg(long, default_value = "haiku")]
        model: String,
        /// Make at most this many calls in this run
        #[arg(long)]
        calls: Option<usize>,
        /// Show how much would be asked, and ask nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Show what the graph holds, how many sections wait for a model's
    /// links and the first files the last build left unread
    Status,
    /// Serve query, explain, path and the linking of documents as MCP tools
    /// on stdin and stdout, for agents that take tools that way
    Mcp,
    /// Connect loomgraph to the agents on this machine: the plugin for
    /// Claude Code, the MCP server and a plugin for Antigravity, the MCP
    /// server for Codex, Gemini CLI and Cursor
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
    /// or opens a source file
    PreToolUse,
}

/// Why a command gave no answer; each has its exit status.
enum Exit {
    Error(String),
    Lookup(answer::Failure),
    /// The answer, already printed, says nothing was found.
    Nothing(u8),
}

impl From<String> for Exit {
    fn from(message: String) -> Self {
        Exit::Error(message)
    }
}

impl From<answer::Failure> for Exit {
    fn from(failure: answer::Failure) -> Self {
        Exit::Lookup(failure)
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Build { root } => run_build(&root).map_err(Exit::from),
        Command::Query {
            question,
            graph,
            depth,
            budget,
            json,
        } => run_query(&question, graph, Options { depth, budget }, json),
        Command::Explain {
            name,
            graph,
            budget,
            json,
        } => run_explain(&name, graph, budget, json),
        Command::View { graph } => run_view(graph).map_err(Exit::from),
        Command::Path {
            from,
            to,
            graph,
            json,
        } => run_path(&from, &to, graph, json),
        Command::LinkDocs {
            model,
            calls,
            dry_run,
        } => run_link_docs(&model, calls, dry_run).map_err(Exit::from),
        Command::Status => run_status().map_err(Exit::from),
        Command::Mcp => run_mcp().map_err(Exit::from),
        Command::Install => run_install(true),
        Command::Uninstall => run_install(false),
        Command::Hook { event } => {
            run_hook(&event);
            Ok(())
        }
    };
    let (message, code) = match result {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Exit::Error(m)) => (m, 1),
        Err(Exit::Lookup(answer::Failure::Ambiguous(m))) => (m, 3),
        Err(Exit::Lookup(answer::Failure::Missing(m))) => (m, 4),
        Err(Exit::Nothing(code)) => return ExitCode::from(code),
    };
    eprintln!("loomgraph: {message}");
    ExitCode::from(code)
}

fn run_build(root: &Path) -> Result<(), String> {
    let fresh::Built {
        graph,
        summary,
        seconds,
        path,
    } = fresh::rebuild(root)?;
    let parsed: Vec<String> = summary
        .parsed
        .iter()
        .map(|(lang, n)| format!("{lang} {n}"))
        .collect();
    println!(
        "{} files, parsed: {}{}. {} nodes, {} edges in {:.1}s: {}",
        summary.files,
        if parsed.is_empty() {
            "none".to_owned()
        } else {
            parsed.join(", ")
        },
        if summary.kept > 0 {
            format!(", {} unchanged", summary.kept)
        } else {
            String::new()
        },
        graph.nodes.len(),
        graph.edges.len(),
        seconds,
        path.display()
    );
    if !summary.skipped.is_empty() {
        println!("{NOT_READ}: {}", summary.skipped.join(", "));
    }
    Ok(())
}

/// What `build` and `status` say before the paths a build left unread.
const NOT_READ: &str = "Not read, over 1 MiB, not UTF-8 or can't be opened";

/// `n` files, in words.
fn files(n: usize) -> String {
    if n == 1 {
        "1 file".to_owned()
    } else {
        format!("{n} files")
    }
}

fn run_view(graph: Option<PathBuf>) -> Result<(), String> {
    let (path, loaded) = locate(graph)?;
    let path = std::path::absolute(&path).unwrap_or(path);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    // The project's folder: the one that holds loomgraph-out/.
    let project = dir
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| "graph".to_owned(), |n| n.to_string_lossy().into_owned());
    let out = dir.join("graph.html");
    loomgraph::view::write(&out, &loaded, &project)?;
    println!("{}", out.display());
    Ok(())
}

/// The graph named by `--graph`, else the one of the project here, built
/// first when it is missing or stale, and its path. A build is told on
/// stderr, so stdout stays the answer.
fn locate(graph: Option<PathBuf>) -> Result<(PathBuf, Graph), String> {
    if let Some(path) = graph {
        let loaded = Graph::load(&path)?;
        return Ok((path, loaded));
    }
    let (_, path, graph) = project_graph(|root, b| {
        eprintln!(
            "loomgraph: built the graph of {}: {} nodes, {} edges in {:.1}s",
            root.display(),
            b.graph.nodes.len(),
            b.graph.edges.len(),
            b.seconds
        );
        // Else the answer's "no node is named" would be all they hear of a
        // file that was never parsed.
        if !b.summary.skipped.is_empty() {
            eprintln!(
                "loomgraph: {} not read, over 1 MiB, not UTF-8 or can't be opened: \
                 loomgraph-out/unread lists them",
                files(b.summary.skipped.len())
            );
        }
    })?;
    Ok((path, graph))
}

/// `path` as an answer names it: from the folder here, when it is inside.
fn shown(path: &Path) -> String {
    let here = std::env::current_dir().unwrap_or_default();
    path.strip_prefix(&here)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The graph named by `--graph` or the project's, and how to show its path.
fn open(graph: Option<PathBuf>) -> Result<(Graph, String), String> {
    let (path, loaded) = locate(graph)?;
    Ok((loaded, shown(&path)))
}

fn run_query(
    question: &str,
    graph: Option<PathBuf>,
    options: Options,
    json: bool,
) -> Result<(), Exit> {
    let (graph, shown) = open(graph)?;
    let reply = answer::ask(&graph, question, options, &shown, json);
    print!("{}", reply.text);
    if reply.found {
        Ok(())
    } else {
        Err(Exit::Nothing(4))
    }
}

fn run_explain(name: &str, graph: Option<PathBuf>, budget: usize, json: bool) -> Result<(), Exit> {
    let (graph, shown) = open(graph)?;
    print!("{}", answer::explain(&graph, name, budget, &shown, json)?);
    Ok(())
}

fn run_path(from: &str, to: &str, graph: Option<PathBuf>, json: bool) -> Result<(), Exit> {
    let (graph, shown) = open(graph)?;
    let reply = answer::route(&graph, from, to, &shown, json)?;
    print!("{}", reply.text);
    if reply.found {
        Ok(())
    } else {
        Err(Exit::Nothing(5))
    }
}

/// The project here, the path of its graph and the graph, built first when
/// it is missing or stale; `told` hears of a build.
fn project_graph(
    told: impl FnOnce(&Path, &fresh::Built),
) -> Result<(PathBuf, PathBuf, Graph), String> {
    let here = std::env::current_dir().map_err(|e| e.to_string())?;
    let root = fresh::project(&here)?;
    let (path, built) = fresh::ensure(&root)?;
    let graph = match built {
        Some(b) => {
            told(&root, &b);
            b.graph
        }
        None => Graph::load(&path)?,
    };
    Ok((root, path, graph))
}

fn run_link_docs(model: &str, calls: Option<usize>, dry_run: bool) -> Result<(), String> {
    let (root, _, graph) = project_graph(|_, _| {})?;
    if dry_run {
        let plan = about::plan(&root, &graph);
        let files = about::files(&graph);
        println!(
            "{} sections wait for links: {} calls, {} bytes to send with the list of {} files \
             in each.",
            plan.sections(),
            plan.calls.len(),
            plan.chars(&files),
            files.len()
        );
        if !plan.too_long.is_empty() {
            println!("{}", too_long(&plan.too_long));
        }
        return Ok(());
    }
    let report = about::link(
        &root,
        &graph,
        calls,
        &mut |rules, question| about::ask_claude(rules, question, model),
        &mut |line| eprintln!("loomgraph: {line}"),
    );
    // Built either way: the answers kept before a failed call belong in it.
    // Why a call failed is said even when the build fails too.
    let (report, built) = match (report, fresh::rebuild(&root)) {
        (Ok(report), Ok(built)) => (report, built),
        (Err(e), Ok(_)) | (Ok(_), Err(e)) => return Err(e),
        (Err(e), Err(build)) => return Err(format!("{e}\nloomgraph: {build}")),
    };
    println!(
        "Made {} calls: {} sections linked, {} about nothing, {} to ask again. Tokens: {} in \
         ({} of them from the cache), {} out. {} nodes, {} edges: {}",
        report.calls,
        report.linked,
        report.nothing,
        report.rejected + report.unanswered,
        report.input_tokens,
        report.cached_tokens,
        report.output_tokens,
        built.graph.nodes.len(),
        built.graph.edges.len(),
        built.path.display()
    );
    let left = about::plan(&root, &built.graph);
    if left.sections() > 0 {
        println!(
            "{} sections still wait: run `loomgraph link-docs` again.",
            left.sections()
        );
    }
    if !left.too_long.is_empty() {
        println!("{}", too_long(&left.too_long));
    }
    Ok(())
}

fn too_long(sections: &[about::Section]) -> String {
    let ids: Vec<&str> = sections.iter().map(|s| s.id.as_str()).collect();
    format!("Too long to ask about, never linked: {}", ids.join(", "))
}

fn run_status() -> Result<(), String> {
    let (root, path, graph) = project_graph(|_, _| {})?;
    let by_model = graph
        .edges
        .iter()
        .filter(|e| e.relation == about::RELATION)
        .count();
    println!(
        "Graph: {} ({} nodes, {} edges, {by_model} of them from a model)",
        shown(&path),
        graph.nodes.len(),
        graph.edges.len()
    );
    match about::status(&root, &graph) {
        Ok(s) => {
            println!(
                "Sections of documents: {}. Linked by a model {}, about nothing in the tree {}, \
                 waiting {}, too long to ask {}.",
                s.sections, s.linked, s.nothing, s.waiting, s.too_long
            );
            if s.waiting > 0 {
                println!("Run `loomgraph link-docs` to ask about the waiting ones.");
            }
        }
        Err(e) => println!(
            "Sections of documents: not counted, the model's answers can't be read: {e}. Fix or \
             remove the file."
        ),
    }
    let unread = fresh::unread(&root);
    if !unread.is_empty() {
        const SHOWN: usize = 5;
        let more = unread.len().saturating_sub(SHOWN);
        println!(
            "{NOT_READ}: {}: {}{}",
            files(unread.len()),
            unread[..unread.len() - more].join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        );
    }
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

fn run_install(install: bool) -> Result<(), Exit> {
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
        let done = if install { "connected" } else { "disconnected" };
        return Err(Exit::Error(format!("not every agent was {done}")));
    }
    Ok(())
}
