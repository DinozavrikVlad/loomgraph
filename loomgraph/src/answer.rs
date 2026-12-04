//! The answers of `query`, `explain` and `path`, worded the same on the
//! command line and through the MCP server.

use std::fmt::Write as _;

use crate::graph::Graph;
use crate::lookup::{
    Found, describe, find, path, render_explain, render_explain_json, render_path, render_path_json,
};
use crate::query::{Options, query, render, render_json};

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

/// `query`: the part of the graph that answers `question`; JSON is whole,
/// text keeps to the budget. `shown` names the graph in the text.
#[must_use]
pub fn ask(graph: &Graph, question: &str, options: Options, shown: &str, json: bool) -> String {
    let answer = query(graph, question, options);
    if json {
        render_json(graph, &answer)
    } else {
        render(graph, &answer, shown, options.budget)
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
) -> Result<String, Failure> {
    let (a, b) = (one(graph, from)?, one(graph, to)?);
    if a == b {
        return Err(Failure::Ambiguous(format!(
            "`{from}` and `{to}` both name {}; name two different nodes",
            graph.nodes[a].id
        )));
    }
    let found = path(graph, a, b);
    Ok(if json {
        render_path_json(graph, found.as_ref())
    } else {
        render_path(graph, found.as_ref(), (from, to), shown)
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
