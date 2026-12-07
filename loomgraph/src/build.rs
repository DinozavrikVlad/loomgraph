//! Builds the graph of a folder: walks it, parses every file it has a
//! grammar for and every Markdown document, and resolves names and links
//! across files.

use std::collections::BTreeMap;
use std::path::Path;

use rayon::prelude::*;

use crate::about;
use crate::cache::{Cache, Line, Parsed};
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
    /// Files parsed by this build, by language.
    pub parsed: BTreeMap<&'static str, usize>,
    /// Files whose text the last build parsed, taken from it.
    pub kept: usize,
    /// What was left unread, sorted: a file with a grammar too big or not
    /// UTF-8, a folder that can't be opened, with `/` at the end.
    pub skipped: Vec<String>,
}

/// What the walk of a folder found.
#[derive(Debug, Default)]
pub struct Walk {
    /// The files, by their paths under the folder with `/` between the
    /// parts, sorted.
    pub files: Vec<String>,
    /// What the walk could not take, sorted: a folder that can't be opened,
    /// with `/` at the end, or a file whose path is not UTF-8, as a lossy
    /// reading spells it. Left out of the graph.
    pub unread: Vec<String>,
}

/// The files of `root` that git would track: `.gitignore` is honored even
/// outside a repository, hidden files are kept, `.git` and the output
/// folders of loomgraph and Graphify are not. A folder inside that can't be
/// opened is left out and named, so one such folder doesn't cost the whole
/// tree its graph. So is a file whose path is not UTF-8: its path as text
/// would name another file, or none.
///
/// # Errors
/// `root` is not a folder or can't be read.
pub fn walk(root: &Path) -> Result<Walk, String> {
    if !root.is_dir() {
        return Err(format!("no folder {}", root.display()));
    }
    let mut out = Walk::default();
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
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                let rel = error_path(&e).and_then(|p| Some((p, p.strip_prefix(root).ok()?)));
                match rel {
                    Some((full, rel)) if !rel.as_os_str().is_empty() => {
                        let mut shown = slashed(rel);
                        if std::fs::symlink_metadata(full).is_ok_and(|m| m.is_dir()) {
                            shown.push('/');
                        }
                        out.unread.push(shown);
                        continue;
                    }
                    _ => return Err(e.to_string()),
                }
            }
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        if rel.to_str().is_some() {
            out.files.push(slashed(rel));
        } else {
            out.unread.push(slashed(rel));
        }
    }
    out.files.sort();
    out.unread.sort();
    Ok(out)
}

/// `rel` with `/` between its parts, read lossily: what is not UTF-8 is
/// only ever shown.
fn slashed(rel: &Path) -> String {
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.join("/")
}

/// The path a walk's error is about, if it names one.
fn error_path(e: &ignore::Error) -> Option<&Path> {
    match e {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithDepth { err, .. } | ignore::Error::WithLineNumber { err, .. } => {
            error_path(err)
        }
        _ => None,
    }
}

/// Adds to each Rust file the functions that the tree's `macro_rules!`
/// macros write where it invokes them as items. A macro is known by name
/// across the tree; one whose definitions disagree on the argument that
/// names the function is left alone.
fn expand_fn_macros(root: &Path, read: &mut [Read]) {
    let mut by_name: BTreeMap<&str, Option<usize>> = BTreeMap::new();
    for m in read.iter().flat_map(|r| &r.source.facts.fn_macros) {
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
    read.par_iter_mut().for_each(|Read { source, .. }| {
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

/// What reading one file gave.
struct Read {
    source: Source,
    /// The text of a manifest: `Cargo.toml`, `go.mod`, `pubspec.yaml`.
    manifest: Option<String>,
    /// A file with a grammar left unparsed.
    skipped: bool,
    sections: Vec<about::Section>,
    /// The parse for the next build, if the file was parsed.
    line: Option<Line>,
    /// Whether the parse came from the last build.
    kept: bool,
}

/// Whether a build reads the text of the file at `path`: code, a Markdown
/// document, a manifest, or a file with no extension, whose first line may
/// name the program that runs it. Any other file is a node by its path alone, so
/// its size and time of change can't change the graph. A file too big to
/// parse still counts: its size decides whether it is parsed.
pub(crate) fn reads(path: &str) -> bool {
    Lang::of(path).is_some() || is_manifest(path) || doc::is_markdown(path) || Lang::bare(path)
}

/// `Cargo.toml`, `go.mod` or `pubspec.yaml`.
fn is_manifest(path: &str) -> bool {
    path.rsplit('/')
        .next()
        .is_some_and(|n| matches!(n, "Cargo.toml" | "go.mod" | "pubspec.yaml"))
}

/// Reads and parses the file at `path`, unless `last` holds the parse of
/// its text.
fn read_file(root: &Path, path: &str, last: Option<Line>) -> Result<Read, String> {
    let full = root.join(path);
    let lang = Lang::of_file(path, &full);
    let manifest = is_manifest(path);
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
    let mut line = None;
    let mut kept = false;
    let parsed = match &text {
        Some(text) if lang.is_some() || markdown => {
            let hash = crate::fresh::hash(text);
            let parsed = match last.as_ref().and_then(|l| l.parse(hash)) {
                Some(parsed) => {
                    kept = true;
                    parsed
                }
                None => Parsed {
                    facts: lang.map_or_else(FileFacts::default, |l| extract(l, text)),
                    doc: markdown.then(|| doc::read(text)),
                },
            };
            line = Some(match last.filter(|_| kept) {
                Some(last) => last,
                None => Line::new(path, hash, &parsed)?,
            });
            parsed
        }
        _ => Parsed {
            facts: FileFacts::default(),
            doc: None,
        },
    };
    let sections = match (&text, &parsed.doc) {
        (Some(text), Some(doc)) => about::sections_of(path, text, doc),
        _ => vec![],
    };
    let skipped = (lang.is_some() || markdown) && text.is_none();
    let source = Source {
        path: path.to_owned(),
        lang: if skipped { None } else { lang },
        facts: parsed.facts,
        doc: parsed.doc,
    };
    Ok(Read {
        source,
        manifest: text.filter(|_| manifest),
        skipped,
        sections,
        line,
        kept,
    })
}

/// Builds the graph of `root`.
///
/// # Errors
/// `root` can't be walked.
pub fn build(root: &Path) -> Result<(Graph, Summary), String> {
    let (graph, summary, _) = build_from(root, Cache::default())?;
    Ok((graph, summary))
}

/// Builds the graph of `root`, taking from `cache` the parse of each file
/// whose text it holds. Returns too every file's parse, in the order of
/// their paths, for the next build.
pub(crate) fn build_from(
    root: &Path,
    mut cache: Cache,
) -> Result<(Graph, Summary, Vec<Line>), String> {
    let Walk {
        files: paths,
        unread,
    } = walk(root)?;
    let last: Vec<Option<Line>> = paths.iter().map(|p| cache.take(p)).collect();
    let read: Result<Vec<Read>, String> = paths
        .par_iter()
        .zip(last)
        .map(|(path, last)| read_file(root, path, last))
        .collect();
    let mut read = read?;
    expand_fn_macros(root, &mut read);
    let mut summary = Summary {
        files: paths.len(),
        ..Summary::default()
    };
    let mut manifests = BTreeMap::new();
    let mut sources = Vec::with_capacity(read.len());
    let mut sections = vec![];
    let mut lines = vec![];
    for read in read {
        let source = read.source;
        sections.extend(read.sections);
        lines.extend(read.line);
        if read.skipped {
            summary.skipped.push(source.path.clone());
        } else if read.kept {
            summary.kept += 1;
        } else if let Some(lang) = source.lang {
            *summary.parsed.entry(lang.name()).or_default() += 1;
        } else if source.doc.is_some() {
            *summary.parsed.entry("markdown").or_default() += 1;
        }
        if let Some(text) = read.manifest {
            manifests.insert(source.path.clone(), text);
        }
        sources.push(source);
    }
    summary.skipped.extend(unread);
    summary.skipped.sort();
    let (nodes, mut edges) = resolve(&sources, &manifests);
    edges.extend(about::edges(&sections, &about::Store::load(root), &nodes));
    let mut graph = Graph {
        format: FORMAT,
        nodes,
        edges,
    };
    graph.normalize();
    Ok((graph, summary, lines))
}
