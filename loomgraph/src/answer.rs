//! The answers of `query`, `explain` and `path`, worded the same on the
//! command line and through the MCP server.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

use serde::Serialize;

use crate::graph::{Edge, Graph, Node, Via};
use crate::lookup::{self, Found, Link, Route, Step, find, path};
use crate::query::{Answer, Options, query};

/// Why a name gave no answer. The message lists the nodes to choose from.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The name fits several nodes.
    Ambiguous(String),
    /// The name fits none.
    Missing(String),
}

impl Failure {
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Failure::Ambiguous(m) | Failure::Missing(m) => m,
        }
    }
}

/// What the agent is told of a build that left `n` files unread, to follow
/// a subject: it never sees a build's stderr, and "no node is named" would
/// be all it hears of a file that was never parsed.
#[must_use]
pub fn left_unread(n: usize) -> Option<String> {
    let files = if n == 1 {
        "1 file".to_owned()
    } else {
        format!("{n} files")
    };
    (n > 0).then(|| {
        format!(
            "left {files} unread (over 1 MiB, not UTF-8 or can't be opened): \
             loomgraph-out/unread lists them."
        )
    })
}

/// An answer, which may say that nothing was found.
pub struct Reply {
    pub text: String,
    /// The question matched a node, or the path exists.
    pub found: bool,
}

/// `query`: the part of the graph that answers `question`; JSON is whole,
/// text keeps to the budget. `shown` names the graph in the text.
#[must_use]
pub fn ask(graph: &Graph, question: &str, options: Options, shown: &str, json: bool) -> Reply {
    let answer = query(graph, question, options);
    let text = if json {
        render_json(graph, &answer)
    } else {
        render(graph, &answer, shown, options.budget)
    };
    Reply {
        text,
        found: !answer.seeds.is_empty(),
    }
}

/// `explain`: the node `name` points at and every edge it has.
///
/// # Errors
/// `name` fits several nodes or none.
pub fn explain(
    graph: &Graph,
    name: &str,
    budget: usize,
    shown: &str,
    json: bool,
) -> Result<String, Failure> {
    let at = one(graph, name)?;
    Ok(if json {
        render_explain_json(graph, at)
    } else {
        render_explain(graph, at, shown, budget)
    })
}

/// `path`: the shortest chain of edges from the node `from` names to the
/// one `to` names.
///
/// # Errors
/// A name fits several nodes or none, or both name the same node.
pub fn route(
    graph: &Graph,
    from: &str,
    to: &str,
    shown: &str,
    json: bool,
) -> Result<Reply, Failure> {
    let (a, b) = (one(graph, from)?, one(graph, to)?);
    if a == b {
        return Err(Failure::Ambiguous(format!(
            "`{from}` and `{to}` both name {}; name two different nodes",
            graph.nodes[a].id
        )));
    }
    let found = path(graph, a, b);
    let text = if json {
        render_path_json(graph, found.as_ref())
    } else {
        render_path(graph, found.as_ref(), (from, to), shown)
    };
    Ok(Reply {
        text,
        found: found.is_some(),
    })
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

/// `id (kind, L12)`.
#[must_use]
fn describe(node: &Node) -> String {
    match (node.file.is_empty(), node.line) {
        (true, _) | (false, 0) => format!("{} ({})", node.id, node.kind),
        (false, line) => format!("{} ({}, L{line})", node.id, node.kind),
    }
}

/// `Graph: path (12 nodes, 30 edges)`, the first line of every answer.
fn header(graph: &Graph, graph_name: &str) -> String {
    format!(
        "Graph: {graph_name} ({} nodes, {} edges)",
        graph.nodes.len(),
        graph.edges.len()
    )
}

/// ` (via type)` after an edge that rests on something, else nothing.
fn via(edge: &Edge) -> String {
    edge.via
        .map_or_else(String::new, |v| format!(" (via {})", v.name()))
}

/// The edges between shown nodes, those touching a seed first.
fn shown_edges<'g>(graph: &'g Graph, shown: &[usize], seeds: &[usize]) -> Vec<&'g Edge> {
    let ids: HashSet<&str> = shown.iter().map(|&i| graph.nodes[i].id.as_str()).collect();
    let seed_ids: BTreeSet<&str> = seeds.iter().map(|&i| graph.nodes[i].id.as_str()).collect();
    let mut edges: Vec<&Edge> = graph
        .edges
        .iter()
        .filter(|e| ids.contains(e.source.as_str()) && ids.contains(e.target.as_str()))
        .collect();
    edges.sort_by_key(|e| {
        !(seed_ids.contains(e.source.as_str()) || seed_ids.contains(e.target.as_str()))
    });
    edges
}

/// Says what `via` means, for an answer that shows one.
const VIA_LEGEND: &str = "A link's `via` is what it rests on, most certain first: type (of the value), path (a written qualifier), import, file, imported-file, folder, tree (the one definition by that name there).\n";

/// The answer as text for an agent, cut to about `budget` tokens. Nodes come
/// first, best first, then the edges between them.
#[must_use]
fn render(graph: &Graph, answer: &Answer, graph_name: &str, budget: usize) -> String {
    let chars = budget.saturating_mul(3);
    let mut header = header(graph, graph_name);
    if answer.seeds.is_empty() {
        let _ = write!(
            header,
            "\nNo node matches the question. Name a function, type or file as it is spelled in the code."
        );
        return header + "\n";
    }
    let mut seeds: Vec<&str> = vec![];
    for &i in &answer.seeds {
        let label = graph.nodes[i].label.as_str();
        if !seeds.contains(&label) {
            seeds.push(label);
        }
    }
    let _ = write!(
        header,
        " | Matched: {} | Seeds: {} | {} nodes found",
        answer.terms.join(", "),
        seeds.join(", "),
        answer.found.len()
    );
    let mut body = String::new();
    let mut shown = vec![];
    // Nodes take at most two thirds, so the edges between them still show.
    let node_chars = chars / 3 * 2;
    for &i in &answer.found {
        let line = format!("NODE {}", describe(&graph.nodes[i]));
        if !shown.is_empty() && body.len() + line.len() + 1 > node_chars {
            break;
        }
        body.push_str(&line);
        body.push('\n');
        shown.push(i);
    }
    let mut edges_cut = 0;
    let mut via_shown = false;
    let edges = shown_edges(graph, &shown, &answer.seeds);
    for (n, e) in edges.iter().enumerate() {
        let via = via(e);
        let line = format!("EDGE {} --{}--> {}{via}\n", e.source, e.relation, e.target);
        if body.len() + line.len() > chars {
            edges_cut = edges.len() - n;
            break;
        }
        via_shown |= e.via.is_some();
        body.push_str(&line);
    }
    let cut = answer.found.len() - shown.len();
    if cut > 0 || edges_cut > 0 {
        let _ = write!(
            header,
            "\nShowing {} nodes; {cut} nodes and {edges_cut} edges cut by the budget of ~{budget} tokens; a larger budget shows more.",
            shown.len()
        );
    }
    if via_shown {
        header.push('\n');
        header.push_str(VIA_LEGEND.trim_end());
    }
    format!("{header}\n\n{body}")
}

#[derive(Serialize)]
struct JsonAnswer<'g> {
    terms: &'g [String],
    seeds: Vec<&'g str>,
    nodes: Vec<&'g Node>,
    edges: Vec<&'g Edge>,
}

/// The whole answer as JSON, with no budget.
#[must_use]
fn render_json(graph: &Graph, answer: &Answer) -> String {
    let nodes: Vec<&Node> = answer.found.iter().map(|&i| &graph.nodes[i]).collect();
    let json = JsonAnswer {
        terms: &answer.terms,
        seeds: answer
            .seeds
            .iter()
            .map(|&i| graph.nodes[i].id.as_str())
            .collect(),
        edges: shown_edges(graph, &answer.found, &answer.seeds),
        nodes,
    };
    serde_json::to_string_pretty(&json).unwrap_or_default() + "\n"
}

fn link_line(graph: &Graph, link: &Link) -> String {
    let arrow = if link.out { "-->" } else { "<--" };
    let mut text = format!("  {arrow} {}", describe(&graph.nodes[link.other]));
    if link.edge.line > 0 {
        let _ = write!(text, " at {}:{}", link.edge.file, link.edge.line);
    }
    text.push_str(&via(link.edge));
    text.push('\n');
    text
}

/// `... 40 more in 3 files: a.rs (30), b.rs (8), c.rs (2)`
fn cut_line(graph: &Graph, cut: &[Link]) -> String {
    let mut per_file: HashMap<&str, usize> = HashMap::new();
    for link in cut {
        let node = &graph.nodes[link.other];
        let file = if node.file.is_empty() {
            &node.id
        } else {
            &node.file
        };
        *per_file.entry(file).or_default() += 1;
    }
    let mut files: Vec<(&str, usize)> = per_file.into_iter().collect();
    files.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let named: Vec<String> = files
        .iter()
        .take(5)
        .map(|(f, n)| format!("{f} ({n})"))
        .collect();
    let rest = files.len().saturating_sub(5);
    format!(
        "  ... {} more in {} files: {}{}\n",
        cut.len(),
        files.len(),
        named.join(", "),
        if rest > 0 {
            format!(", and {rest} more files")
        } else {
            String::new()
        }
    )
}

/// The node and its edges as text for an agent, cut to about `budget`
/// tokens. Each group gets a fair share of what is left, so a node called
/// from hundreds of places still shows what it calls; what a group can't
/// show is counted by file.
#[must_use]
fn render_explain(graph: &Graph, at: usize, graph_name: &str, budget: usize) -> String {
    let groups = lookup::explain(graph, at);
    let mut out = header(graph, graph_name) + "\n";
    let _ = writeln!(out, "NODE {}", describe(&graph.nodes[at]));
    if !graph.nodes[at].summary.is_empty() {
        let _ = writeln!(out, "  {}", graph.nodes[at].summary);
    }
    if groups.is_empty() {
        out.push_str("No edges.\n");
        return out;
    }
    let counts: Vec<String> = groups
        .iter()
        .map(|(title, links)| format!("{} {}", title.to_lowercase(), links.len()))
        .collect();
    let _ = writeln!(out, "Edges: {}", counts.join(", "));
    if groups
        .iter()
        .flat_map(|(_, l)| l)
        .any(|l| l.edge.via.is_some())
    {
        out.push_str(VIA_LEGEND);
    }
    let mut left = budget.saturating_mul(3).saturating_sub(out.len());
    for (n, (title, links)) in groups.iter().enumerate() {
        let share = left / (groups.len() - n);
        let mut text = format!("\n{title} ({}):\n", links.len());
        let mut shown = 0;
        for link in links {
            let line = link_line(graph, link);
            if shown >= 3 && text.len() + line.len() > share {
                break;
            }
            text.push_str(&line);
            shown += 1;
        }
        if shown < links.len() {
            text.push_str(&cut_line(graph, &links[shown..]));
        }
        left = left.saturating_sub(text.len());
        out.push_str(&text);
    }
    out
}

#[derive(Serialize)]
struct JsonLink<'g> {
    relation: &'g str,
    direction: &'static str,
    node: &'g Node,
    #[serde(skip_serializing_if = "str::is_empty")]
    file: &'g str,
    #[serde(skip_serializing_if = "is_zero")]
    line: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    via: Option<Via>,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn json_link<'g>(graph: &'g Graph, edge: &'g Edge, node: usize, out: bool) -> JsonLink<'g> {
    JsonLink {
        relation: &edge.relation,
        direction: if out { "out" } else { "in" },
        node: &graph.nodes[node],
        file: &edge.file,
        line: edge.line,
        via: edge.via,
    }
}

/// The node and all its edges as JSON, with no budget.
#[must_use]
fn render_explain_json(graph: &Graph, at: usize) -> String {
    #[derive(Serialize)]
    struct Json<'g> {
        node: &'g Node,
        edges: Vec<JsonLink<'g>>,
    }
    let edges = lookup::explain(graph, at)
        .into_iter()
        .flat_map(|(_, links)| links)
        .map(|l| json_link(graph, l.edge, l.other, l.out))
        .collect();
    let json = Json {
        node: &graph.nodes[at],
        edges,
    };
    serde_json::to_string_pretty(&json).unwrap_or_default() + "\n"
}

fn step_line(graph: &Graph, step: &Step) -> String {
    let node = describe(&graph.nodes[step.node]);
    let Some(edge) = step.edge else {
        return format!("  {node}\n");
    };
    let arrow = if step.forward {
        format!("--{}-->", edge.relation)
    } else {
        format!("<--{}--", edge.relation)
    };
    let place = if edge.line > 0 {
        format!(" at {}:{}", edge.file, edge.line)
    } else {
        String::new()
    };
    format!("  {arrow} {node}{place}{}\n", via(edge))
}

/// The path as text for an agent.
#[must_use]
fn render_path(
    graph: &Graph,
    route: Option<&Route>,
    names: (&str, &str),
    graph_name: &str,
) -> String {
    let mut out = header(graph, graph_name) + "\n";
    let Some(route) = route else {
        let _ = writeln!(
            out,
            "No path from `{}` to `{}`, even ignoring the edges' direction.",
            names.0, names.1
        );
        return out;
    };
    let steps = route.steps.len() - 1;
    if route.follows_direction {
        let _ = writeln!(out, "Path, {steps} steps:");
    } else {
        let _ = writeln!(
            out,
            "No path follows the edges' direction; ignoring it, {steps} steps:"
        );
    }
    for step in &route.steps {
        out.push_str(&step_line(graph, step));
    }
    out
}

/// The path as JSON.
#[must_use]
fn render_path_json(graph: &Graph, route: Option<&Route>) -> String {
    #[derive(Serialize)]
    struct Json<'g> {
        found: bool,
        follows_direction: bool,
        start: Option<&'g Node>,
        steps: Vec<JsonLink<'g>>,
    }
    let json = Json {
        found: route.is_some(),
        follows_direction: route.is_some_and(|r| r.follows_direction),
        start: route.map(|r| &graph.nodes[r.steps[0].node]),
        steps: route.map_or_default(|r| {
            r.steps
                .iter()
                .filter_map(|s| Some(json_link(graph, s.edge?, s.node, s.forward)))
                .collect()
        }),
    };
    serde_json::to_string_pretty(&json).unwrap_or_default() + "\n"
}
