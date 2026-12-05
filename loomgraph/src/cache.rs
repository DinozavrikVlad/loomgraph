//! What each file's parse gave, kept from one build to the next under the
//! hash of the file's text. A build parses again only the files whose text
//! the last build didn't see and resolves the whole tree as before, so its
//! graph is the one a build from nothing gives: a file's parse depends on
//! its path and text alone, and all that reaches across files comes after.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::doc::DocFacts;
use crate::extract::FileFacts;

/// Next to the graph.
pub(crate) const FILE: &str = "parsed.jsonl";

/// One file's parse.
#[derive(Serialize, Deserialize)]
pub(crate) struct Parsed {
    pub facts: FileFacts,
    pub doc: Option<DocFacts>,
}

/// One file's parse as a line of the file: the hash of the text it was
/// parsed from, the path as a JSON string, and the parse as JSON, apart by
/// tabs. JSON escapes the tabs and line ends inside, so a line is read
/// without reading the parse, which only a file that hasn't changed needs.
pub(crate) struct Line {
    pub hash: u64,
    pub path: String,
    pub parsed: String,
}

impl Line {
    pub(crate) fn new(path: &str, hash: u64, parsed: &Parsed) -> Result<Line, String> {
        Ok(Line {
            hash,
            path: path.to_owned(),
            parsed: serde_json::to_string(parsed).map_err(|e| format!("{path}: {e}"))?,
        })
    }

    fn read(line: &str) -> Option<Line> {
        let mut parts = line.splitn(3, '\t');
        let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
        let path = serde_json::from_str(parts.next()?).ok()?;
        let parsed = parts.next()?.to_owned();
        Some(Line { hash, path, parsed })
    }

    /// The parse, if the line holds the text with `hash`.
    pub(crate) fn parse(&self, hash: u64) -> Option<Parsed> {
        (self.hash == hash)
            .then(|| serde_json::from_str(&self.parsed).ok())
            .flatten()
    }
}

/// The last build's parses by path.
#[derive(Default)]
pub(crate) struct Cache(HashMap<String, Line>);

impl Cache {
    /// The parses in `path`, none if another program made them: a new
    /// loomgraph may read the same text differently.
    pub(crate) fn load(path: &Path, program: &str) -> Cache {
        let Ok(text) = crate::graph::read_capped(path, crate::graph::MAX_GRAPH) else {
            return Cache::default();
        };
        let mut lines = text.lines();
        if lines.next() != Some(program) {
            return Cache::default();
        }
        Cache(
            lines
                .filter_map(Line::read)
                .map(|l| (l.path.clone(), l))
                .collect(),
        )
    }

    pub(crate) fn take(&mut self, path: &str) -> Option<Line> {
        self.0.remove(path)
    }
}

/// The text of the file that keeps `lines`, made by `program`.
pub(crate) fn text(program: &str, lines: &[Line]) -> String {
    let mut out = String::with_capacity(lines.iter().map(|l| l.parsed.len() + 64).sum());
    out.push_str(program);
    out.push('\n');
    for line in lines {
        let path = serde_json::to_string(&line.path).unwrap_or_default();
        let _ = writeln!(out, "{:016x}\t{path}\t{}", line.hash, line.parsed);
    }
    out
}
