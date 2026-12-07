//! `loomgraph view`: the graph as one HTML file that opens offline. The
//! page carries its style and scripts inline, allowed by their SHA-256
//! hashes in its Content-Security-Policy, and the graph as JSON data that no
//! script runs.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;

use crate::graph::Graph;

mod sha256;
use sha256::sha256;

const STYLE: &str = include_str!("view.css");
/// Sets the theme before the first paint, so a stored choice does not
/// flash the other one.
const BOOT: &str = include_str!("boot.js");
const SCRIPT: &str = include_str!("view.js");
/// Inline, so the browser does not ask the folder for favicon.ico.
const ICON: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E\
%3Cpath d='M4 4L12 6L6 12Z' stroke='%23888' fill='none'/%3E%3Ccircle cx='4' cy='4' r='2.5' fill='%23257de0'/%3E\
%3Ccircle cx='12' cy='6' r='2.5' fill='%23f47230'/%3E%3Ccircle cx='6' cy='12' r='2.5' fill='%2300b894'/%3E%3C/svg%3E";

/// Up to this many folders each keep a color, the last the gray; past it,
/// the seven largest keep theirs and the rest share the gray, "Other". The
/// palette has seven hues that stay apart for color-blind readers.
const HUES: usize = 8;

#[derive(Serialize)]
struct Data<'g> {
    title: &'g str,
    /// Each node: label, kind, file index (-1 for none), line, group.
    nodes: Vec<(&'g str, &'g str, i64, u32, usize)>,
    files: Vec<&'g str>,
    /// Each edge: source, target, relation index, via index (-1 for none).
    edges: Vec<(usize, usize, usize, i64)>,
    relations: Vec<&'g str>,
    vias: Vec<&'static str>,
    /// The folders nodes are colored by; the last is "Other" when there
    /// are more than the palette holds.
    groups: Vec<String>,
}

/// Writes [`page`] to `path` as the graph is written: a link a cloned
/// repository carries at that name is replaced, never written through.
///
/// # Errors
/// The page can't be written.
pub fn write(path: &Path, graph: &Graph, title: &str) -> Result<(), String> {
    crate::fresh::replace(path, &page(graph, title))
}

/// The page for `graph`, titled `title` (the project's folder name).
#[must_use]
pub fn page(graph: &Graph, title: &str) -> String {
    let data = data(graph, title);
    let json = serde_json::to_string(&data).unwrap_or_else(|_| "{}".to_owned());
    // Inside <script>, `</script>` or `<!--` in a name would end the block.
    let json = json.replace('<', "\\u003c");
    let csp = format!(
        "default-src 'none'; script-src 'sha256-{}' 'sha256-{}'; style-src 'sha256-{}'; \
         img-src data:; object-src 'none'; base-uri 'none'; form-action 'none'",
        base64(&sha256(BOOT.as_bytes())),
        base64(&sha256(SCRIPT.as_bytes())),
        base64(&sha256(STYLE.as_bytes())),
    );
    let title = escape(title);
    let mut out = String::with_capacity(json.len() + STYLE.len() + SCRIPT.len() + 2048);
    let _ = write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{csp}\">\n\
         <meta name=\"color-scheme\" content=\"light dark\">\n\
         <link rel=\"icon\" href=\"{ICON}\">\n\
         <meta name=\"description\" content=\"The code graph of {title}, written by loomgraph.\">\n\
         <title>{title}: loomgraph</title>\n<script>{BOOT}</script>\n<style>{STYLE}</style>\n</head>\n"
    );
    out.push_str(&body(&title));
    let _ = write!(
        out,
        "<script type=\"application/json\" id=\"lg-data\">{json}</script>\n<script>{SCRIPT}</script>\n</body>\n</html>\n"
    );
    out
}

fn body(title: &str) -> String {
    format!(
        r##"<body>
<a class="lg-skip" href="#lg-canvas">Skip to the graph</a>
<header class="lg-bar">
  <div class="lg-bar-start" id="lg-bar-start"></div>
  <div class="lg-bar-mid" id="lg-bar-mid"></div>
  <div class="lg-tools lg-bar-end" id="lg-bar-end"></div>
</header>
<main class="lg-main" id="lg-main">
  <canvas class="lg-canvas" id="lg-canvas" tabindex="0"
    aria-label="The graph. Arrow keys move it, plus and minus zoom, 0 fits it; find a node by name in the Find field."></canvas>
  <div class="lg-left" id="lg-left">
    <h1 class="lg-title" id="lg-title"><span class="lg-name">{title}</span> <span class="lg-count" id="lg-count"></span></h1>
    <aside class="lg-details" id="lg-details" aria-labelledby="lg-node" hidden>
      <div class="lg-details-head">
        <h2 class="lg-node" id="lg-node" tabindex="-1"></h2>
        <button class="lg-button" type="button" id="lg-close">Close</button>
      </div>
      <p class="lg-where" id="lg-where"></p>
      <label class="lg-switch"><input type="checkbox" id="lg-only"> <span>Only this node and its links</span></label>
      <div id="lg-links"></div>
    </aside>
  </div>
  <section class="lg-card" id="lg-card" aria-labelledby="lg-card-title">
    <div class="lg-card-head">
      <h2 class="lg-card-title" id="lg-card-title">Settings</h2>
      <button class="lg-button" type="button" id="lg-card-close">Close</button>
    </div>
    <div class="lg-card-top" id="lg-card-top">
      <form class="lg-search" role="search" id="lg-search">
        <label class="lg-label" for="lg-q">Find</label>
        <input class="lg-input" id="lg-q" type="search" autocomplete="off" spellcheck="false"
          role="combobox" aria-expanded="false" aria-controls="lg-results" aria-autocomplete="list">
        <ul class="lg-results" id="lg-results" role="listbox" aria-label="Matching nodes" hidden></ul>
      </form>
      <button class="lg-button" type="button" id="lg-toggle" aria-expanded="true" aria-controls="lg-card-body">Settings</button>
    </div>
    <div class="lg-card-body" id="lg-card-body">
      <details class="lg-sec">
        <summary class="lg-sec-head"><span>Links</span><span class="lg-meta" id="lg-meta-links"></span></summary>
        <div class="lg-checks" id="lg-relations" role="group" aria-label="Links"></div>
      </details>
      <details class="lg-sec">
        <summary class="lg-sec-head"><span>Nodes</span><span class="lg-meta" id="lg-meta-nodes"></span></summary>
        <div class="lg-checks" id="lg-kinds" role="group" aria-label="Nodes"></div>
      </details>
      <details class="lg-sec" open>
        <summary class="lg-sec-head"><span>Folders</span><span class="lg-meta" id="lg-meta-folders"></span></summary>
        <ul class="lg-groups" id="lg-groups" aria-label="Folders"></ul>
      </details>
      <details class="lg-sec">
        <summary class="lg-sec-head"><span>View</span></summary>
        <div class="lg-sec-body">
          <fieldset class="lg-theme">
            <legend class="lg-hidden">Theme</legend>
            <label class="lg-seg"><input type="radio" name="lg-theme" value="light"><span>Light</span></label>
            <label class="lg-seg"><input type="radio" name="lg-theme" value="dark"><span>Dark</span></label>
            <label class="lg-seg"><input type="radio" name="lg-theme" value="system"><span>System</span></label>
          </fieldset>
        </div>
      </details>
    </div>
  </section>
  <div class="lg-float" id="lg-float">
    <button class="lg-button" type="button" id="lg-fit">Fit</button>
  </div>
  <p class="lg-hidden" id="lg-status" role="status"></p>
</main>
"##
    )
}

fn data<'g>(graph: &'g Graph, title: &'g str) -> Data<'g> {
    let mut files: Vec<&str> = graph
        .nodes
        .iter()
        .map(|n| n.file.as_str())
        .filter(|f| !f.is_empty())
        .collect();
    files.sort_unstable();
    files.dedup();
    let file_at: BTreeMap<&str, usize> = files.iter().enumerate().map(|(i, f)| (*f, i)).collect();
    let (groups, group_of) = groups(graph);
    let index: BTreeMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let nodes = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let file = file_at
                .get(n.file.as_str())
                .map_or(-1, |&i| i64::try_from(i).unwrap_or(-1));
            let label = if n.kind == "file" {
                n.id.as_str()
            } else {
                n.label.as_str()
            };
            (label, n.kind.as_str(), file, n.line, group_of[i])
        })
        .collect();
    let mut relations: Vec<&str> = graph.edges.iter().map(|e| e.relation.as_str()).collect();
    relations.sort_unstable();
    relations.dedup();
    let vias = crate::graph::Via::ALL
        .iter()
        .map(|v| v.name())
        .collect::<Vec<_>>();
    let edges = graph
        .edges
        .iter()
        .filter_map(|e| {
            let s = *index.get(e.source.as_str())?;
            let t = *index.get(e.target.as_str())?;
            let r = relations.iter().position(|r| *r == e.relation)?;
            let v = e.via.map_or(-1, |v| {
                crate::graph::Via::ALL
                    .iter()
                    .position(|x| *x == v)
                    .map_or(-1, |i| i64::try_from(i).unwrap_or(-1))
            });
            Some((s, t, r, v))
        })
        .collect();
    Data {
        title,
        nodes,
        files,
        edges,
        relations,
        vias,
        groups,
    }
}

/// Share of all nodes past which the largest folder is split into its
/// subfolders: one color over most of the graph says nothing.
const SPLIT: f64 = 0.4;

/// The folders nodes are colored by, largest first, folded into "Other"
/// past the palette, and each node's index among them. A folder is named
/// from under the one all files share; the largest is split while it holds
/// more than `SPLIT` of the nodes and has subfolders to split into.
fn groups(graph: &Graph) -> (Vec<String>, Vec<usize>) {
    let folders: Vec<Vec<&str>> = graph
        .nodes
        .iter()
        .map(|n| {
            let mut parts: Vec<&str> = n.file.split('/').collect();
            parts.pop();
            parts
        })
        .collect();
    let common = folders
        .iter()
        .zip(&graph.nodes)
        .filter(|(_, n)| !n.file.is_empty())
        .map(|(f, _)| f)
        .reduce(|a, b| if a.len() <= b.len() { a } else { b })
        .map_or(0, |shortest| {
            (0..shortest.len())
                .take_while(|&d| {
                    folders
                        .iter()
                        .zip(&graph.nodes)
                        .filter(|(_, n)| !n.file.is_empty())
                        .all(|(f, _)| f.get(d) == shortest.get(d))
                })
                .count()
        });
    let mut depth: Vec<usize> = folders.iter().map(|f| f.len().min(common + 1)).collect();
    let key = |i: usize, depth: &[usize]| -> String {
        let node = &graph.nodes[i];
        if node.file.is_empty() {
            return if node.id.starts_with("module:") {
                "outside"
            } else {
                "(root)"
            }
            .to_owned();
        }
        let path = folders[i][common..depth[i]].join("/");
        if path.is_empty() {
            "(root)".to_owned()
        } else {
            path
        }
    };
    let mut done = std::collections::BTreeSet::new();
    for _ in 0..HUES {
        let mut sizes: BTreeMap<String, usize> = BTreeMap::new();
        for i in 0..folders.len() {
            *sizes.entry(key(i, &depth)).or_default() += 1;
        }
        let Some((largest, size)) = sizes
            .into_iter()
            .filter(|(k, _)| !done.contains(k))
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        else {
            break;
        };
        #[expect(clippy::cast_precision_loss, reason = "node counts are far below 2^52")]
        if (size as f64) <= SPLIT * folders.len() as f64 {
            break;
        }
        let mut parts = std::collections::BTreeSet::new();
        let mut deeper = depth.clone();
        for i in 0..folders.len() {
            if key(i, &depth) == largest && folders[i].len() > depth[i] {
                deeper[i] += 1;
            }
        }
        for i in 0..folders.len() {
            if key(i, &depth) == largest {
                parts.insert(key(i, &deeper));
            }
        }
        if parts.len() < 2 {
            done.insert(largest);
            continue;
        }
        depth = deeper;
    }
    let keys: Vec<String> = (0..folders.len()).map(|i| key(i, &depth)).collect();
    let mut sizes: BTreeMap<&str, usize> = BTreeMap::new();
    for k in &keys {
        *sizes.entry(k).or_default() += 1;
    }
    let mut ranked: Vec<(&str, usize)> = sizes.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let mut names: Vec<String> = ranked.iter().map(|(g, _)| (*g).to_owned()).collect();
    if names.len() > HUES {
        names.truncate(HUES - 1);
        names.push("Other".to_owned());
    }
    let of = keys
        .iter()
        .map(|k| names.iter().position(|g| g == k).unwrap_or(names.len() - 1))
        .collect();
    (names, of)
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{BOOT, SCRIPT, STYLE, base64, groups, page, sha256};
    use crate::graph::{Edge, Graph, Node, Via};

    fn node(id: &str, label: &str, kind: &str, file: &str) -> Node {
        Node {
            id: id.to_owned(),
            label: label.to_owned(),
            kind: kind.to_owned(),
            file: file.to_owned(),
            line: 1,
            words: vec![],
            summary: String::new(),
        }
    }

    #[test]
    fn the_page_allows_only_its_own_code_and_holds_names_as_data() {
        let graph = Graph {
            format: 1,
            nodes: vec![
                node("src/a.rs", "a.rs", "file", "src/a.rs"),
                node(
                    "src/a.rs::f",
                    "</script><script>alert(1)</script>",
                    "function",
                    "src/a.rs",
                ),
            ],
            edges: vec![Edge {
                source: "src/a.rs".to_owned(),
                target: "src/a.rs::f".to_owned(),
                relation: "contains".to_owned(),
                file: "src/a.rs".to_owned(),
                line: 1,
                via: Some(Via::Tree),
            }],
        };
        let html = page(&graph, "a<b");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<title>a&lt;b: loomgraph</title>"));
        for code in [BOOT, SCRIPT, STYLE] {
            let hash = format!("'sha256-{}'", base64(&sha256(code.as_bytes())));
            assert!(html.contains(&hash), "no hash for a block");
            assert!(html.contains(code), "a block is not inline as hashed");
        }
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("base-uri 'none'"));
        assert!(html.contains("object-src 'none'"));
        assert!(!html.contains("unsafe-"));
        // Only the page's own three blocks and the data open a script.
        assert_eq!(html.matches("<script").count(), 3);
        assert!(html.contains("\\u003c/script>\\u003cscript>alert(1)"));
    }

    #[test]
    fn the_hash_is_sha256_in_base64() {
        // The FIPS 180-4 example and the empty message.
        assert_eq!(
            base64(&sha256(b"abc")),
            "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
        );
        assert_eq!(
            base64(&sha256(b"")),
            "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
        );
        assert_eq!(base64(b"ab"), "YWI=");
    }

    /// The owner's choice of 2026-12-03: fitting puts the graph in the
    /// middle of the window, under the settings card if need be, while a
    /// picked node stays clear of it. No browser runs here, so this reads
    /// the script.
    #[test]
    fn fitting_centers_on_the_window_and_a_picked_node_avoids_the_card() {
        let body = |name: &str| {
            let start = SCRIPT
                .find(&format!("function {name}("))
                .unwrap_or_else(|| panic!("no {name}"));
            let end = SCRIPT[start..]
                .find("\n  }\n")
                .map_or(SCRIPT.len(), |e| start + e);
            &SCRIPT[start..end]
        };
        assert!(body("fitTarget").contains("freeBox(false)"));
        assert!(body("middle").contains("freeBox()"));
    }

    #[test]
    fn the_largest_folder_splits_into_its_subfolders() {
        let mut nodes = vec![node("module:rust:serde", "serde", "module", "")];
        for f in [
            "src/a/x.rs",
            "src/a/y.rs",
            "src/a/b/z.rs",
            "src/a/b/w.rs",
            "src/main.rs",
        ] {
            nodes.push(node(f, f, "file", f));
        }
        let graph = Graph {
            format: 1,
            nodes,
            edges: vec![],
        };
        let (names, of) = groups(&graph);
        assert_eq!(names, ["a", "a/b", "(root)", "outside"]);
        assert_eq!(of, [3, 0, 0, 1, 1, 2]);
    }
}
