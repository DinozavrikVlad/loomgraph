//! The graph as it is stored in `graph.json`. The file holds no time and no
//! absolute path, and its nodes and edges are sorted, so the same tree gives
//! the same bytes on any machine.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Bumped when a change to the format would make an older reader wrong.
pub const FORMAT: u32 = 2;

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
    /// The words of the comment above a definition, for a question asked
    /// in words rather than names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// The first sentence of a definition's docstring or doc comment.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

impl Node {
    /// A node with no file or line: a package, a namespace, or a module
    /// from outside the tree.
    #[must_use]
    pub fn unplaced(id: String, label: String, kind: &str) -> Node {
        Node {
            id,
            label,
            kind: kind.to_owned(),
            file: String::new(),
            line: 0,
            words: vec![],
            summary: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    pub source: String,
    pub target: String,
    /// `contains`, `calls`, `imports`, `runs` (a script a file runs),
    /// `implements`, `inherits`, `references` (a read of a constant),
    /// `links` (a document's link), `mentions` (a code span of a document
    /// that names a file or a definition) or `about` (a model's link from a
    /// section to what it describes).
    pub relation: String,
    /// Where the edge was read; empty for a package's `contains`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub line: u32,
    /// What decided a `calls`, `references`, `implements` or `inherits`
    /// edge; `None` for the others, which parsing alone gives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Via>,
}

/// What a link between definitions rests on, the most certain first. An
/// agent trusts a `tree` edge less than a `type` edge: it holds only
/// because the tree has one definition by that name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Via {
    /// The type of the value it is called on: written, inferred from an
    /// assignment, or `self`.
    Type,
    /// A qualifier that names a module, a package or a type:
    /// `Store::save()`, `pkg.Run()`, `crate::db::open()`.
    Path,
    /// A name the file imports.
    Import,
    /// The one definition by that name in the same file.
    File,
    /// The one in the files this file imports.
    ImportedFile,
    /// The one in the same folder.
    Folder,
    /// The one in the whole tree.
    Tree,
}

impl Via {
    /// Every kind, most certain first.
    pub const ALL: [Via; 7] = [
        Via::Type,
        Via::Path,
        Via::Import,
        Via::File,
        Via::ImportedFile,
        Via::Folder,
        Via::Tree,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Via::Type => "type",
            Via::Path => "path",
            Via::Import => "import",
            Via::File => "file",
            Via::ImportedFile => "imported-file",
            Via::Folder => "folder",
            Via::Tree => "tree",
        }
    }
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
    /// and drops repeated edges, keeping the first place each was read and
    /// the most certain `via` of any.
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
            let same = (&a.source, &a.relation, &a.target) == (&b.source, &b.relation, &b.target);
            if same && let (Some(x), Some(y)) = (a.via, b.via) {
                b.via = Some(x.min(y));
            }
            same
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
        let text = read_capped(path, MAX_GRAPH)
            .map_err(|e| format!("can't read {}: {e}", path.display()))?;
        let graph: Graph = serde_json::from_str(&text)
            .map_err(|e| format!("{} is not a loomgraph graph: {e}", path.display()))?;
        if graph.format != FORMAT {
            return Err(format!(
                "{} has format {}, this loomgraph reads {FORMAT}: build it again with `loomgraph build <folder>`",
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

/// The largest graph or parse cache read: 30 times the largest measured.
pub(crate) const MAX_GRAPH: u64 = 512 << 20;

/// The text of the file at `path`, refused past `max` bytes: a clone can
/// carry a file of any size in the output folder.
///
/// # Errors
/// The file can't be read, isn't UTF-8, or is longer than `max`.
pub(crate) fn read_capped(path: &Path, max: u64) -> std::io::Result<String> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > max {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("it is over {} MiB", max >> 20),
        ));
    }
    let mut text = String::new();
    // Read no further than `max` should the file grow meanwhile.
    file.take(max).read_to_string(&mut text)?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::{Edge, Graph, Via};

    fn call(line: u32, via: Via) -> Edge {
        Edge {
            source: "a.rs::f".to_owned(),
            target: "b.rs::g".to_owned(),
            relation: "calls".to_owned(),
            file: "a.rs".to_owned(),
            line,
            via: Some(via),
        }
    }

    /// One call found by name alone and another through the value's type
    /// make one edge, at the first place, as certain as the surer of them.
    #[test]
    fn a_repeated_edge_keeps_the_most_certain_via() {
        let mut graph = Graph {
            edges: vec![call(9, Via::Type), call(3, Via::Tree)],
            ..Graph::default()
        };
        graph.normalize();
        assert_eq!(
            graph.edges,
            [Edge {
                line: 3,
                ..call(3, Via::Type)
            }]
        );
    }
}
