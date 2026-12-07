//! The Markdown documents of the tree: their sections, links and mentions.

use std::collections::HashMap;

use super::{Resolver, dir_of, join, normalize};
use crate::doc::section_id;
use crate::graph::{Edge, Node};

/// Documents: a node for each heading, nested as the headings are, an
/// edge for each link to a file or heading in the tree, and one for each
/// code span that names a file or exactly one definition. A link that
/// leads outside the tree or to nothing is no edge.
impl Resolver<'_> {
    pub(super) fn documents(&self, nodes: &mut Vec<Node>, edges: &mut Vec<Edge>) {
        let names = Names::new(nodes);
        let mut mentions = vec![];
        for s in self.sources {
            let Some(doc) = &s.doc else {
                continue;
            };
            let id = |at: Option<usize>| {
                at.map_or_else(
                    || s.path.clone(),
                    |at| section_id(&s.path, &doc.sections[at].slug),
                )
            };
            for (at, section) in doc.sections.iter().enumerate() {
                nodes.push(Node {
                    id: id(Some(at)),
                    label: section.title.clone(),
                    kind: "section".to_owned(),
                    file: s.path.clone(),
                    line: section.line,
                    words: vec![],
                    summary: String::new(),
                });
                edges.push(Edge {
                    source: id(section.parent),
                    target: id(Some(at)),
                    relation: "contains".to_owned(),
                    file: s.path.clone(),
                    line: section.line,
                    via: None,
                });
            }
            for link in &doc.links {
                let Some(target) = self.link_target(&s.path, &link.dest) else {
                    continue;
                };
                let source = id(link.from);
                if source != target {
                    edges.push(Edge {
                        source,
                        target,
                        relation: "links".to_owned(),
                        file: s.path.clone(),
                        line: link.line,
                        via: None,
                    });
                }
            }
            for mention in &doc.mentions {
                let target = self
                    .mentioned_file(&s.path, &mention.text)
                    .or_else(|| names.find(nodes, &mention.text));
                let Some(target) = target else {
                    continue;
                };
                let source = id(mention.from);
                if source != target && target != s.path {
                    mentions.push(Edge {
                        source,
                        target,
                        relation: "mentions".to_owned(),
                        file: s.path.clone(),
                        line: mention.line,
                        via: None,
                    });
                }
            }
        }
        edges.append(&mut mentions);
    }

    /// The file a code span names as a path (`src/doc.rs`, `docs/`,
    /// `main.rs:12`): from the document's folder, else from the root, else
    /// the one file whose path ends so. A folder stands for its `README.md`.
    fn mentioned_file(&self, from: &str, text: &str) -> Option<String> {
        let text = text.trim();
        let path = text
            .rsplit_once(':')
            .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '-'))
            .map_or(text, |(p, _)| p);
        let looks_like_path = path.contains('/')
            || path
                .rsplit_once('.')
                .is_some_and(|(stem, ext)| !stem.is_empty() && is_extension(ext));
        if !looks_like_path
            || path.starts_with('~')
            || path.contains(['*', '?', '{', ' ', '<', '$'])
            || has_scheme(path)
            || path.starts_with("//")
        {
            return None;
        }
        let as_file = |p: String| -> Option<String> {
            if self.exists(&p) {
                return Some(p);
            }
            let readme = join(&p, "README.md");
            self.exists(&readme).then_some(readme)
        };
        let local = match path.strip_prefix('/') {
            Some(rooted) => normalize(rooted),
            None => normalize(&join(dir_of(from), path)),
        };
        if let Some(found) = local.filter(|p| !p.is_empty()).and_then(as_file) {
            return Some(found);
        }
        let tail = normalize(path).filter(|p| !p.is_empty())?;
        if let Some(found) = as_file(tail.clone()) {
            return Some(found);
        }
        self.ending(&format!("/{tail}"))
    }

    /// The node a link in the document at `from` points to: a heading when
    /// the anchor names one, else the file. A folder stands for its
    /// `README.md`, as on GitHub, and `/` starts at the root of the tree.
    fn link_target(&self, from: &str, dest: &str) -> Option<String> {
        if has_scheme(dest) || dest.starts_with("//") {
            return None;
        }
        let (path, anchor) = dest.split_once('#').unwrap_or((dest, ""));
        let path = decode(path.split_once('?').map_or(path, |(p, _)| p));
        let file = if path.is_empty() {
            from.to_owned()
        } else if let Some(rooted) = path.strip_prefix('/') {
            normalize(rooted)?
        } else {
            normalize(&join(dir_of(from), &path))?
        };
        let file = if self.exists(&file) {
            file
        } else {
            let readme = join(&file, "README.md");
            if !self.exists(&readme) {
                return None;
            }
            readme
        };
        let anchor = decode(anchor).to_lowercase();
        let named = !anchor.is_empty()
            && self.sources[self.by_path[file.as_str()]]
                .doc
                .as_ref()
                .is_some_and(|d| d.sections.iter().any(|s| s.slug == anchor));
        Some(if named {
            section_id(&file, &anchor)
        } else {
            file
        })
    }
}

/// `rs`, `md`, `toml`: what ends a file name, as opposed to the method in
/// `store.save` or the version in `v1.2`.
fn is_extension(ext: &str) -> bool {
    (1..=10).contains(&ext.len())
        && ext
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && ext.starts_with(|c: char| c.is_ascii_lowercase())
}

/// Definitions by their own name, the part after the last `::`, for the
/// code spans of documents.
struct Names {
    by_name: HashMap<String, Vec<usize>>,
}

impl Names {
    fn new(nodes: &[Node]) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, node) in nodes.iter().enumerate() {
            if matches!(
                node.kind.as_str(),
                "file" | "section" | "package" | "module"
            ) {
                continue;
            }
            let own = node.label.rsplit("::").next().unwrap_or_default();
            by_name.entry(own.to_owned()).or_default().push(at);
        }
        Names { by_name }
    }

    /// The definition a code span names, when it is shaped like code
    /// (`Store::save`, `tax.Rate`, `send_report`, `run()`, `OrderClient`) and
    /// exactly one definition fits: by its name or the end of its id first,
    /// else by a name qualified with its owner, file or folder. A plain word
    /// (`build`, `Windows`, `INFO`) is too often a command, a product or a
    /// value that one definition happens to share.
    fn find(&self, nodes: &[Node], text: &str) -> Option<String> {
        let name = text.trim();
        let (name, called) = match name.strip_suffix("()") {
            Some(n) => (n, true),
            None => (name, false),
        };
        let parts: Vec<&str> = name.split("::").flat_map(|p| p.split('.')).collect();
        let ident = |p: &str| {
            p.starts_with(|c: char| c.is_alphabetic() || c == '_')
                && p.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        if !parts.iter().all(|p| ident(p)) {
            return None;
        }
        let own = parts[parts.len() - 1];
        let humped =
            own.chars().any(char::is_lowercase) && own.chars().skip(1).any(char::is_uppercase);
        let code_shaped = called || parts.len() > 1 || own.contains('_') || humped;
        if !code_shaped {
            return None;
        }
        let candidates = self.by_name.get(own)?;
        let pick = |fits: &dyn Fn(&Node) -> bool| -> Vec<usize> {
            candidates
                .iter()
                .copied()
                .filter(|&at| fits(&nodes[at]))
                .collect()
        };
        let mut hits = pick(&|n| {
            crate::lookup::same(&n.label, name, false)
                || crate::lookup::ends_with(&n.id, name, false)
        });
        if hits.is_empty() {
            hits = pick(&|n| crate::lookup::qualified(n, name, false));
        }
        match hits.as_slice() {
            [one] => Some(nodes[*one].id.clone()),
            _ => None,
        }
    }
}

/// `https:`, `mailto:` and the like: the link leaves the tree.
fn has_scheme(dest: &str) -> bool {
    dest.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// `%20` → ` `; text that doesn't decode to UTF-8 stays as written.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                at += 3;
            }
            (b, _) => {
                out.push(b);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}
