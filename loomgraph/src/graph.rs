//! The graph as it is stored in `graph.json`. The file holds no time and no
//! absolute path, and its nodes and edges are sorted, so the same tree gives
//! the same bytes on any machine.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Bumped when a change to the format would make an older reader wrong.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// A file's path from the root, a definition's `path::Owner::name`, a
    /// heading's `path#anchor`, a Go package's directory with a trailing
    /// `/`, or `module:<lang>:<name>` for something imported from outside
    /// the tree.
    pub id: String,
    /// The name as an agent would type it: `Store::save`, `main.rs`; a
    /// heading's text.
    pub label: String,
    /// `file`, `package`, `module`, `section` (a heading) or a definition's
    /// kind.
    pub kind: String,
    /// The file the node is defined in; empty for a module from outside.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// 1-based; 0 for a file, a package or a module.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub source: String,
    pub target: String,
    /// `contains`, `calls`, `imports`, `implements`, `inherits`,
    /// `references` (a read of a constant) or `links` (a document's link).
    pub relation: String,
    /// Where the edge was read; empty for a package's `contains`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub line: u32,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Graph {
    pub format: u32,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

impl Graph {
    /// Sorts nodes by id and edges by source, relation, target and place,
    /// and drops repeated edges, keeping the first place each was read.
    pub fn normalize(&mut self) {
        self.nodes.sort_by(|a, b| a.id.cmp(&b.id));
        self.nodes.dedup_by(|a, b| a.id == b.id);
        self.edges.sort_by(|a, b| {
            (&a.source, &a.relation, &a.target, &a.file, a.line).cmp(&(
                &b.source,
                &b.relation,
                &b.target,
                &b.file,
                b.line,
            ))
        });
        self.edges.dedup_by(|a, b| {
            (&a.source, &a.relation, &a.target) == (&b.source, &b.relation, &b.target)
        });
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }

    /// Reads a graph written by `loomgraph build`.
    ///
    /// # Errors
    /// The file can't be read, isn't a graph, or has a format this version
    /// doesn't know.
    pub fn load(path: &Path) -> Result<Graph, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("can't read {}: {e}", path.display()))?;
        let graph: Graph = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not a loomgraph graph: {e}", path.display()))?;
        if graph.format != FORMAT {
            return Err(format!(
                "{} has format {}, this loomgraph reads {FORMAT}: run `loomgraph build` again",
                path.display(),
                graph.format
            ));
        }
        Ok(graph)
    }

    /// The position of each node by id.
    #[must_use]
    pub fn index(&self) -> HashMap<&str, usize> {
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect()
    }
}
