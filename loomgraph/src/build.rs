//! Builds the graph of a folder: walks it, parses every file it has a
//! grammar for and every Markdown document, and resolves names and links
//! across files.

use std::collections::BTreeMap;
use std::path::Path;

use rayon::prelude::*;

use crate::about;
use crate::doc;
use crate::extract::{DefKind, FileFacts, extract};
use crate::graph::{FORMAT, Graph};
use crate::lang::Lang;
use crate::resolve::{Source, resolve};

/// Where `build` writes, under the folder it reads.
pub const OUT_DIR: &str = "loomgraph-out";

/// A bigger file is kept as a node but not parsed: past this size it is
/// generated or vendored code, and parsing it costs more than it tells.
pub(crate) const MAX_PARSE: u64 = 1024 * 1024;

#[derive(Debug, Default)]
pub struct Summary {
    pub files: usize,
    /// Parsed files by language.
    pub parsed: BTreeMap<&'static str, usize>,
    /// Files with a grammar left unparsed: too big or not UTF-8.
    pub skipped: Vec<String>,
}

/// The files of `root` that git would track: `.gitignore` is honored even
/// outside a repository, hidden files are kept, `.git` and the output
/// folders of loomgraph and Graphify are not.
///
/// # Errors
/// `root` can't be read.
pub fn files(root: &Path) -> Result<Vec<String>, String> {
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    let mut out = vec![];
    let walk = ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(e.depth() > 0
                && e.file_type().is_some_and(|t| t.is_dir())
                && matches!(name.as_ref(), ".git" | OUT_DIR | "graphify-out"))
        })
        .build();
    for entry in walk {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let rel: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        out.push(rel.join("/"));
    }
    out.sort();
    Ok(out)
}

/// Adds to each Rust file the functions that the tree's `macro_rules!`
/// macros write where it invokes them as items. A macro is known by name
/// across the tree; one whose definitions disagree on the argument that
/// names the function is left alone.
fn expand_fn_macros(root: &Path, read: &mut [(Source, Option<String>, bool, Vec<about::Section>)]) {
    let mut by_name: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    for m in read.iter().flat_map(|(s, _, _, _)| &s.facts.fn_macros) {
        by_name
            .entry(&m.name)
            .and_modify(|arg| {
                if *arg != Some(m.arg) {
                    *arg = None;
                }
            })
            .or_insert(Some(m.arg));
    }
    let by_name: BTreeMap<String, usize> = by_name
        .into_iter()
        .filter_map(|(name, arg)| Some((name.to_owned(), arg?)))
        .collect();
    if by_name.is_empty() {
        return;
    }
    read.par_iter_mut().for_each(|(source, _, _, _)| {
        let items: Vec<_> = source
            .facts
            .macro_items
            .iter()
            .filter_map(|item| Some((item.clone(), *by_name.get(&item.name)?)))
            .collect();
        if items.is_empty() {
            return;
        }
        let Ok(text) = std::fs::read_to_string(root.join(&source.path)) else {
            return;
        };
        for (item, arg) in items {
            if let Some(facts) = crate::rust_macros::expand(&text, &item, arg) {
                // The calls the arguments' tokens gave the file or module
                // now come from the function; the invocation stays.
                let lines = crate::rust_macros::lines(&text, &item);
                let defs = &source.facts.defs;
                source.facts.calls.retain(|c| {
                    !lines.contains(&c.line)
                        || (c.macro_call && c.name == item.name)
                        || c.from.is_some_and(|d| defs[d].kind != DefKind::Module)
                });
                source.facts.absorb(facts);
            }
        }
    });
}

/// Builds the graph of `root`.
///
/// # Errors
/// `root` can't be walked.
pub fn build(root: &Path) -> Result<(Graph, Summary), String> {
    let paths = files(root)?;
    let mut read: Vec<(Source, Option<String>, bool, Vec<about::Section>)> = paths
        .par_iter()
        .map(|path| {
            let lang = Lang::of(path);
            let full = root.join(path);
            let manifest = path
                .rsplit('/')
                .next()
                .is_some_and(|n| matches!(n, "Cargo.toml" | "go.mod" | "pubspec.yaml"));
            let markdown = doc::is_markdown(path);
            let small = std::fs::metadata(&full).is_ok_and(|m| m.len() <= MAX_PARSE);
            let text = if (lang.is_some() || manifest || markdown) && small {
                std::fs::read_to_string(&full).ok()
            } else {
                None
            };
            let lang = lang.map(|l| match &text {
                Some(text) => l.refined(path, text),
                None => l,
            });
            let facts = match (lang, &text) {
                (Some(lang), Some(text)) => extract(lang, text),
                _ => FileFacts::default(),
            };
            let doc = match &text {
                Some(text) if markdown => Some(doc::read(text)),
                _ => None,
            };
            let sections = match (&text, &doc) {
                (Some(text), Some(doc)) => about::sections_of(path, text, doc),
                _ => vec![],
            };
            let skipped = (lang.is_some() || markdown) && text.is_none();
            let source = Source {
                path: path.clone(),
                lang: if skipped { None } else { lang },
                facts,
                doc,
            };
            (source, text.filter(|_| manifest), skipped, sections)
        })
        .collect();
    expand_fn_macros(root, &mut read);
    let mut summary = Summary {
        files: paths.len(),
        ..Summary::default()
    };
    let mut manifests = BTreeMap::new();
    let mut sources = Vec::with_capacity(read.len());
    let mut sections = vec![];
    for (source, manifest, skipped, of_doc) in read {
        sections.extend(of_doc);
        if skipped {
            summary.skipped.push(source.path.clone());
        } else if let Some(lang) = source.lang {
            *summary.parsed.entry(lang.name()).or_default() += 1;
        } else if source.doc.is_some() {
            *summary.parsed.entry("markdown").or_default() += 1;
        }
        if let Some(text) = manifest {
            manifests.insert(source.path.clone(), text);
        }
        sources.push(source);
    }
    let (nodes, mut edges) = resolve(&sources, &manifests);
    edges.extend(about::edges(&sections, &about::Store::load(root), &nodes));
    let mut graph = Graph {
        format: FORMAT,
        nodes,
        edges,
    };
    graph.normalize();
    Ok((graph, summary))
}
