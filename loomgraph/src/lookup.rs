//! Answers about nodes named outright: `explain` shows one node and every
//! edge it has, `path` the shortest chain of edges from one node to another.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt::Write as _;

use serde::Serialize;

use crate::graph::{Edge, Graph, Node, Via};
use crate::query::{self, Options, hub_limit};

/// What a name given on the command line points at.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    One(usize),
    /// Several nodes fit equally well, in the graph's order.
    Many(Vec<usize>),
    /// Nothing fits; these nodes have a close name, best first.
    None(Vec<usize>),
}

/// Finds the node a name points at, trying in turn its id
/// (`src/store.rs::Store::save`), its label (`Store::save`, `main.rs`), the
/// end of its id after a `/` or `::` (`store.rs::Store::save`, `save`), and a
/// name qualified as code spells it (`Store.save`, `store::save`,
/// `tax.Rate`). The first of these that fits
/// any node decides; when it fits several, the name is ambiguous. Case
/// counts, unless nothing fits with it.
#[must_use]
pub fn find(graph: &Graph, name: &str) -> Found {
    let name = name.trim().trim_end_matches("()");
    if name.is_empty() {
        return Found::None(vec![]);
    }
    if let Some(i) = graph
        .nodes
        .iter()
        .position(|n| n.id == name || n.id.strip_suffix('/') == Some(name))
    {
        return Found::One(i);
    }
    for fold in [false, true] {
        let tiers: [&dyn Fn(&Node) -> bool; 3] = [
            &|n| same(&n.label, name, fold),
            &|n| ends_with(&n.id, name, fold),
            &|n| qualified(n, name, fold),
        ];
        for fits in tiers {
            let hits: Vec<usize> = (0..graph.nodes.len())
                .filter(|&i| fits(&graph.nodes[i]))
                .collect();
            match hits.as_slice() {
                [] => {}
                [one] => return Found::One(*one),
                _ => return Found::Many(hits),
            }
        }
    }
    let close = query::query(graph, name, Options::default());
    Found::None(close.seeds.into_iter().take(5).collect())
}

pub(crate) fn same(a: &str, b: &str, fold: bool) -> bool {
    if fold {
        a.chars()
            .flat_map(char::to_lowercase)
            .eq(b.chars().flat_map(char::to_lowercase))
    } else {
        a == b
    }
}

/// `id` ends with `name` right after a `/` or a `::`.
pub(crate) fn ends_with(id: &str, name: &str, fold: bool) -> bool {
    let Some(at) = id.len().checked_sub(name.len()) else {
        return false;
    };
    if at == 0 || !id.is_char_boundary(at) {
        return false;
    }
    let (head, tail) = id.split_at(at);
    same(tail, name, fold) && (head.ends_with('/') || head.ends_with("::"))
}

/// A name qualified the way code names it from elsewhere: by its owner with
/// a dot (`Store.save`), or by its file or a folder above the file, as in
/// Rust's `flags::parse`, a crate's `shop_tax::rate` (the folder
/// `shop-tax`) and Go's `tax.Rate`.
pub(crate) fn qualified(node: &Node, name: &str, fold: bool) -> bool {
    let Some((qualifier, last)) = name.rsplit_once("::").or_else(|| name.rsplit_once('.')) else {
        return false;
    };
    if matches!(node.kind.as_str(), "file" | "section") || qualifier.is_empty() || last.is_empty() {
        return false;
    }
    if name.contains('.') && ends_with(&node.id, &name.replace('.', "::"), fold) {
        return true;
    }
    let own = node.label.rsplit("::").next().unwrap_or_default();
    let qualifier = qualifier
        .rsplit(['.', ':'])
        .next()
        .unwrap_or_default()
        .replace('-', "_");
    let mut parts = node.file.rsplit('/');
    let stem = parts
        .next()
        .and_then(|f| f.split('.').next())
        .unwrap_or_default();
    same(own, last, fold)
        && std::iter::once(stem)
            .chain(parts)
            .any(|part| same(&part.replace('-', "_"), &qualifier, fold))
}

/// `id (kind, L12)`.
#[must_use]
pub fn describe(node: &Node) -> String {
    match (node.file.is_empty(), node.line) {
        (true, _) | (false, 0) => format!("{} ({})", node.id, node.kind),
        (false, line) => format!("{} ({}, L{line})", node.id, node.kind),
    }
}

/// One edge of a node, seen from that node.
#[derive(Debug, Clone, Copy)]
pub struct Link<'g> {
    pub edge: &'g Edge,
    /// The node at the other end.
    pub other: usize,
    /// The edge leaves the node.
    pub out: bool,
}

/// The edge groups of `explain`, in the order shown: what places the node
/// first, what it contains last, since a file contains a great deal.
const GROUPS: &[(&str, bool, &str)] = &[
    ("contains", false, "Contained in"),
    ("calls", true, "Calls"),
    ("calls", false, "Called by"),
    ("references", true, "References"),
    ("references", false, "Referenced by"),
    ("implements", true, "Implements"),
    ("implements", false, "Implemented by"),
    ("inherits", true, "Inherits from"),
    ("inherits", false, "Inherited by"),
    ("imports", true, "Imports"),
    ("imports", false, "Imported by"),
    ("runs", true, "Runs"),
    ("runs", false, "Run by"),
    ("links", true, "Links to"),
    ("links", false, "Linked from"),
    ("mentions", true, "Mentions"),
    ("mentions", false, "Mentioned in"),
    ("about", true, "About, by a model"),
    ("about", false, "Described by, says a model"),
    ("contains", true, "Contains"),
];

/// Every edge of the node at `at`, grouped as `explain` shows them, each
/// group sorted by the other end's id.
#[must_use]
pub fn explain(graph: &Graph, at: usize) -> Vec<(String, Vec<Link<'_>>)> {
    let index = graph.index();
    let id = graph.nodes[at].id.as_str();
    let mut groups: BTreeMap<(usize, String, bool), Vec<Link>> = BTreeMap::new();
    for edge in &graph.edges {
        let (out, other) = if edge.source == id {
            (true, edge.target.as_str())
        } else if edge.target == id {
            (false, edge.source.as_str())
        } else {
            continue;
        };
        let Some(&other) = index.get(other) else {
            continue;
        };
        let rank = GROUPS
            .iter()
            .position(|(r, o, _)| *r == edge.relation && *o == out)
            .unwrap_or(GROUPS.len());
        groups
            .entry((rank, edge.relation.clone(), out))
            .or_default()
            .push(Link { edge, other, out });
    }
    groups
        .into_iter()
        .map(|((rank, relation, out), mut links)| {
            links.sort_by(|a, b| graph.nodes[a.other].id.cmp(&graph.nodes[b.other].id));
            let title = GROUPS.get(rank).map_or_else(
                || format!("{relation} ({})", if out { "out" } else { "in" }),
                |(_, _, t)| (*t).to_owned(),
            );
            (title, links)
        })
        .collect()
}

fn link_line(graph: &Graph, link: &Link) -> String {
    let arrow = if link.out { "-->" } else { "<--" };
    let mut text = format!("  {arrow} {}", describe(&graph.nodes[link.other]));
    if link.edge.line > 0 {
        let _ = write!(text, " at {}:{}", link.edge.file, link.edge.line);
    }
    if let Some(via) = link.edge.via {
        let _ = write!(text, " (via {})", via.name());
    }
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

fn header(graph: &Graph, graph_name: &str) -> String {
    format!(
        "Graph: {graph_name} ({} nodes, {} edges)\n",
        graph.nodes.len(),
        graph.edges.len()
    )
}

/// The node and its edges as text for an agent, cut to about `budget`
/// tokens. Each group gets a fair share of what is left, so a node called
/// from hundreds of places still shows what it calls; what a group can't
/// show is counted by file.
#[must_use]
pub fn render_explain(graph: &Graph, at: usize, graph_name: &str, budget: usize) -> String {
    let groups = explain(graph, at);
    let mut out = header(graph, graph_name);
    let _ = writeln!(out, "NODE {}", describe(&graph.nodes[at]));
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
        out.push_str(query::VIA_LEGEND);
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
pub fn render_explain_json(graph: &Graph, at: usize) -> String {
    #[derive(Serialize)]
    struct Json<'g> {
        node: &'g Node,
        edges: Vec<JsonLink<'g>>,
    }
    let edges = explain(graph, at)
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

/// One step of a path: the node reached and the edge taken to it.
#[derive(Debug, Clone, Copy)]
pub struct Step<'g> {
    pub node: usize,
    /// `None` for the first node.
    pub edge: Option<&'g Edge>,
    /// The edge was taken from its source to its target.
    pub forward: bool,
}

#[derive(Debug)]
pub struct Route<'g> {
    pub steps: Vec<Step<'g>>,
    /// Every edge was taken forward, except a `contains` taken back up from
    /// a definition to what holds it.
    pub follows_direction: bool,
}

/// The shortest path from one node to another. It first follows the edges'
/// direction, the way a call or an import goes; it may also go from a
/// definition up to its file, since a definition is reached through what
/// holds it. If no such path exists, it looks again in any direction, but
/// then doesn't pass through a hub. It never passes through a module from
/// outside the tree: two files that import the same library aren't
/// connected by it. Of equally short paths it takes the first by id, so the
/// answer is the same on every run.
#[must_use]
pub fn path(graph: &Graph, from: usize, to: usize) -> Option<Route<'_>> {
    let index = graph.index();
    let ends: Vec<(usize, usize, &Edge)> = graph
        .edges
        .iter()
        .filter_map(|e| {
            Some((
                *index.get(e.source.as_str())?,
                *index.get(e.target.as_str())?,
                e,
            ))
        })
        .collect();
    let mut degree = vec![0; graph.nodes.len()];
    for &(s, t, _) in &ends {
        degree[s] += 1;
        degree[t] += 1;
    }
    let hub = hub_limit(&degree);
    for follows_direction in [true, false] {
        let mut adjacent: Vec<Vec<Step>> = vec![vec![]; graph.nodes.len()];
        for &(s, t, edge) in &ends {
            adjacent[s].push(Step {
                node: t,
                edge: Some(edge),
                forward: true,
            });
            if !follows_direction || edge.relation == "contains" {
                adjacent[t].push(Step {
                    node: s,
                    edge: Some(edge),
                    forward: false,
                });
            }
        }
        let passable = |n: usize| {
            let node = &graph.nodes[n];
            !(node.kind == "module" && node.file.is_empty())
                && (follows_direction || degree[n] < hub)
        };
        if let Some(steps) = walk(graph, &mut adjacent, from, to, passable) {
            return Some(Route {
                steps,
                follows_direction,
            });
        }
    }
    None
}

fn walk<'g>(
    graph: &Graph,
    adjacent: &mut [Vec<Step<'g>>],
    from: usize,
    to: usize,
    passable: impl Fn(usize) -> bool,
) -> Option<Vec<Step<'g>>> {
    for list in adjacent.iter_mut() {
        // By id, a forward edge before a backward one, then by relation.
        list.sort_by(|a, b| {
            graph.nodes[a.node]
                .id
                .cmp(&graph.nodes[b.node].id)
                .then(b.forward.cmp(&a.forward))
                .then(
                    a.edge
                        .map(|e| &e.relation)
                        .cmp(&b.edge.map(|e| &e.relation)),
                )
        });
    }
    let mut came: Vec<Option<Step>> = vec![None; graph.nodes.len()];
    let mut seen = vec![false; graph.nodes.len()];
    seen[from] = true;
    let mut queue = VecDeque::from([from]);
    while let Some(n) = queue.pop_front() {
        if n == to {
            let mut steps = vec![];
            let mut at = to;
            while let Some(step) = came[at] {
                steps.push(Step { node: at, ..step });
                at = step.node;
            }
            steps.push(Step {
                node: from,
                edge: None,
                forward: true,
            });
            steps.reverse();
            return Some(steps);
        }
        if n != from && !passable(n) {
            continue;
        }
        for step in &adjacent[n] {
            if !seen[step.node] {
                seen[step.node] = true;
                // Remember where the step came from in `node`; it is put
                // back to the node reached when the path is read out.
                came[step.node] = Some(Step { node: n, ..*step });
                queue.push_back(step.node);
            }
        }
    }
    None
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
    let mut place = if edge.line > 0 {
        format!(" at {}:{}", edge.file, edge.line)
    } else {
        String::new()
    };
    if let Some(via) = edge.via {
        let _ = write!(place, " (via {})", via.name());
    }
    format!("  {arrow} {node}{place}\n")
}

/// The path as text for an agent.
#[must_use]
pub fn render_path(
    graph: &Graph,
    route: Option<&Route>,
    names: (&str, &str),
    graph_name: &str,
) -> String {
    let mut out = header(graph, graph_name);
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
pub fn render_path_json(graph: &Graph, route: Option<&Route>) -> String {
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

#[cfg(test)]
mod tests {
    use super::ends_with;

    #[test]
    fn a_name_ends_an_id_only_at_a_separator() {
        assert!(ends_with("src/store.rs::Store::save", "save", false));
        assert!(ends_with(
            "src/store.rs::Store::save",
            "store.rs::Store::save",
            false
        ));
        assert!(ends_with("src/main.rs", "main.rs", false));
        assert!(!ends_with("src/store.rs::Store::autosave", "save", false));
        assert!(!ends_with("save", "save", false));
    }
}
