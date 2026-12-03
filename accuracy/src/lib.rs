//! How close loomgraph's `calls` edges come to a compiler's. A SCIP index
//! (`rust-analyzer scip`, `scip-typescript` and the like) lists every
//! reference to a function as the compiler resolved it; each reference
//! inside another function or a constant is a pair "caller calls callee",
//! and so is each `calls` edge of the graph. A node is matched to a SCIP
//! definition by its file and line.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use loomgraph::graph::{Graph, Via};
use protobuf::Message;
use std::path::Path;

use scip::types::occurrence::{Typed_enclosing_range, Typed_range};
use scip::types::{Index, MultiLineRange, Occurrence, PositionEncoding, SingleLineRange};

/// `SymbolRole.Definition` in the SCIP schema.
const DEFINITION: i32 = 1;

pub type Pair = (String, String);

#[derive(Debug, Default)]
pub struct Score {
    /// The pairs the index gives.
    pub truth: BTreeSet<Pair>,
    /// The pairs the graph gives, among the functions the index knows.
    pub ours: BTreeSet<Pair>,
    /// Functions left out: the index gives two definitions one symbol
    /// (rust-analyzer does so for test crates that share a file).
    pub duplicates: usize,
    /// References whose caller or callee has no single node of the graph.
    pub unmapped: BTreeMap<&'static str, usize>,
    /// Where the index saw each of its pairs first, `file:line`.
    pub place: HashMap<Pair, String>,
    /// Some symbols of the index whose definition has no single node, by
    /// side: `callee` or `caller`, with the place of the definition.
    pub unmapped_symbols: BTreeMap<&'static str, BTreeSet<String>>,
    /// What the most certain of the graph's edges behind each of its pairs
    /// rests on.
    pub via: HashMap<Pair, Via>,
}

impl Score {
    #[must_use]
    pub fn both(&self) -> usize {
        self.ours.intersection(&self.truth).count()
    }

    /// The share of the graph's pairs the index confirms.
    #[must_use]
    pub fn precision(&self) -> f64 {
        ratio(self.both(), self.ours.len())
    }

    /// Counts a reference whose `side` has no single node, and keeps a few
    /// of those symbols, with the place of their definition, for `--sample`.
    fn unplaced(&mut self, side: &'static str, symbol: &str, at: &(String, i32)) {
        *self.unmapped.entry(side).or_default() += 1;
        let seen = self.unmapped_symbols.entry(side).or_default();
        if seen.len() < 400 {
            seen.insert(format!("{symbol} ({}:{})", at.0, at.1 + 1));
        }
    }

    fn add_ours(&mut self, pairs: Vec<(Pair, Option<Via>)>) {
        for (pair, via) in pairs {
            if let Some(via) = via {
                let at = self.via.entry(pair.clone()).or_insert(via);
                *at = (*at).min(via);
            }
            self.ours.insert(pair);
        }
    }

    /// Per `via`, the graph's pairs that rest on it and how many of them
    /// the index confirms.
    #[must_use]
    pub fn by_via(&self) -> BTreeMap<Via, (usize, usize)> {
        let mut out: BTreeMap<Via, (usize, usize)> = BTreeMap::new();
        for pair in &self.ours {
            if let Some(&via) = self.via.get(pair) {
                let at = out.entry(via).or_default();
                at.0 += 1;
                at.1 += usize::from(self.truth.contains(pair));
            }
        }
        out
    }

    /// The share of the index's pairs the graph finds.
    #[must_use]
    pub fn recall(&self) -> f64 {
        ratio(self.both(), self.truth.len())
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "pair counts stay far below 2^52"
)]
#[must_use]
pub fn ratio(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        return 0.0;
    }
    part as f64 / whole as f64
}

/// Reads an index written by a SCIP indexer.
///
/// # Errors
///
/// When the bytes are not a SCIP index.
pub fn read_index(bytes: &[u8]) -> Result<Index, String> {
    Index::parse_from_bytes(bytes).map_err(|e| format!("not a SCIP index: {e}"))
}

/// A start and an end, each `(line, column)` from 0.
type Span = ((i32, i32), (i32, i32));

/// A SCIP range: `[line, column, end line, end column]`, or three numbers
/// when it ends on the line it starts.
fn span(range: &[i32]) -> Option<Span> {
    match *range {
        [line, column, end] => Some(((line, column), (line, end))),
        [line, column, end_line, end] => Some(((line, column), (end_line, end))),
        _ => None,
    }
}

/// A typed SCIP range, which newer indexers write instead of numbers.
fn typed(single: Option<&SingleLineRange>, multi: Option<&MultiLineRange>) -> Option<Span> {
    single
        .map(|r| ((r.line, r.start_character), (r.line, r.end_character)))
        .or_else(|| {
            multi.map(|r| {
                (
                    (r.start_line, r.start_character),
                    (r.end_line, r.end_character),
                )
            })
        })
}

/// Where an occurrence is, in either form of range.
fn place(occ: &Occurrence) -> Option<Span> {
    span(&occ.range).or_else(|| match &occ.typed_range {
        Some(Typed_range::SingleLineRange(r)) => typed(Some(r), None),
        Some(Typed_range::MultiLineRange(r)) => typed(None, Some(r)),
        _ => None,
    })
}

/// The body around a definition, in either form of range.
fn body(occ: &Occurrence) -> Option<Span> {
    span(&occ.enclosing_range).or_else(|| match &occ.typed_enclosing_range {
        Some(Typed_enclosing_range::SingleLineEnclosingRange(r)) => typed(Some(r), None),
        Some(Typed_enclosing_range::MultiLineEnclosingRange(r)) => typed(None, Some(r)),
        _ => None,
    })
}

/// Where the function a reference names is defined. `Foo()` in Python:
/// scip-python names the class, the graph its `__init__`, as a call of the
/// constructor.
fn callee_of<'f>(
    symbol: &str,
    function: &'f HashMap<&str, (String, i32)>,
    by_descriptor: &HashMap<&str, Option<&str>>,
) -> Option<&'f (String, i32)> {
    function
        .get(symbol)
        .or_else(|| {
            symbol
                .ends_with('#')
                .then(|| function.get(format!("{symbol}__init__().").as_str()))
                .flatten()
        })
        .or_else(|| {
            by_descriptor
                .get(descriptor(symbol))
                .copied()
                .flatten()
                .and_then(|s| function.get(s))
        })
}

/// Each function by its symbol past the package, when one function has it.
/// scip-java names a function of another module of the same build with no
/// package, `maven . . pkg/f().`: such a reference is matched this way.
fn by_descriptor<'f>(
    function: &HashMap<&'f str, (String, i32)>,
) -> HashMap<&'f str, Option<&'f str>> {
    let mut found: HashMap<&str, Option<&str>> = HashMap::new();
    for symbol in function.keys() {
        found
            .entry(descriptor(symbol))
            .and_modify(|one| *one = None)
            .or_insert(Some(symbol));
    }
    found
}

/// A symbol past its scheme and package: `pkg/f().` of
/// `scip-java maven g a 1.0 pkg/f().`.
fn descriptor(symbol: &str) -> &str {
    symbol.splitn(5, ' ').nth(4).unwrap_or(symbol)
}

/// A function or a method: the SCIP descriptor of a method ends in `(…).`.
fn is_function(symbol: &str) -> bool {
    symbol.ends_with(").") && !symbol.starts_with("local ")
}

/// A function, a method, a static or a constant: what can hold a call.
fn is_term(symbol: &str) -> bool {
    symbol.ends_with('.') && !symbol.starts_with("local ")
}

/// The graph's definitions by file and line.
struct Nodes<'g>(HashMap<(&'g str, u32), Vec<&'g str>>);

impl<'g> Nodes<'g> {
    fn new(graph: &'g Graph) -> Self {
        let mut at: HashMap<(&str, u32), Vec<&str>> = HashMap::new();
        for node in &graph.nodes {
            if node.line > 0 && node.kind != "file" && node.kind != "section" {
                at.entry((node.file.as_str(), node.line))
                    .or_default()
                    .push(node.id.as_str());
            }
        }
        Self(at)
    }

    /// The one node defined at a SCIP line, counted from 0.
    fn at(&self, file: &str, line0: i32) -> Option<String> {
        let line = u32::try_from(line0).ok()? + 1;
        match self.0.get(&(file, line))?.as_slice() {
            [one] => Some((*one).to_owned()),
            _ => None,
        }
    }
}

/// Where each function of the index is defined, and the nodes of the
/// functions defined in more than one place under one symbol.
fn functions<'i>(
    index: &'i Index,
    nodes: &Nodes,
    prefix: &str,
) -> (HashMap<&'i str, (String, i32)>, HashSet<String>) {
    let mut function = HashMap::new();
    let mut defined: HashMap<&str, Vec<(String, i32)>> = HashMap::new();
    for doc in &index.documents {
        for occ in &doc.occurrences {
            if occ.symbol_roles & DEFINITION != 0
                && is_function(&occ.symbol)
                && let Some(((line, _), _)) = place(occ)
            {
                let file = format!("{prefix}{}", doc.relative_path);
                function.insert(occ.symbol.as_str(), (file.clone(), line));
                defined.entry(&occ.symbol).or_default().push((file, line));
            }
        }
    }
    // A constructor the graph has no node for, in Dart, Java or Kotlin, is
    // called as its class, as the graph links `Foo()`.
    let mut types: HashMap<&str, (String, i32)> = HashMap::new();
    for doc in &index.documents {
        for occ in &doc.occurrences {
            if occ.symbol_roles & DEFINITION != 0
                && occ.symbol.ends_with('#')
                && let Some(((line, _), _)) = place(occ)
            {
                types.insert(
                    &occ.symbol,
                    (format!("{prefix}{}", doc.relative_path), line),
                );
            }
        }
    }
    // Overloads share one node in the graph: scip-java's `f(+1).` with no
    // node of its own is `f().`'s.
    let firsts: HashMap<String, (String, i32)> = function
        .iter()
        .filter(|(s, _)| !s.contains("(+"))
        .map(|(s, at)| ((*s).to_owned(), at.clone()))
        .collect();
    for (symbol, at) in &mut function {
        if nodes.at(&at.0, at.1).is_none()
            && let Some((name, _)) = symbol.rsplit_once("(+")
            && let Some(first) = firsts.get(&format!("{name}()."))
            && nodes.at(&first.0, first.1).is_some()
        {
            *at = first.clone();
        }
    }
    for (symbol, at) in &mut function {
        if nodes.at(&at.0, at.1).is_none()
            && let Some(class) = symbol
                .strip_suffix("`<constructor>`().")
                .or_else(|| symbol.strip_suffix("`<init>`()."))
            && let Some(place) = types.get(class)
        {
            *at = place.clone();
        }
    }
    let ambiguous = defined
        .values()
        .filter(|places| places.len() > 1)
        .flatten()
        .filter_map(|(file, line)| nodes.at(file, *line))
        .collect();
    (function, ambiguous)
}

/// The byte in `line` a SCIP column points at, in the document's encoding.
fn byte_at(line: &str, column: usize, encoding: PositionEncoding) -> Option<usize> {
    let units = |c: char| match encoding {
        PositionEncoding::UTF16CodeUnitOffsetFromLineStart => c.len_utf16(),
        PositionEncoding::UTF32CodeUnitOffsetFromLineStart => 1,
        _ => c.len_utf8(),
    };
    let mut seen = 0;
    for (byte, c) in line.char_indices() {
        if seen >= column {
            return Some(byte);
        }
        seen += units(c);
    }
    (seen >= column).then_some(line.len())
}

/// Text that opens with a bracket pair, without it: `::<T>`, `<T>`, `[T]`.
fn past_generics(text: &str) -> &str {
    let text = text
        .strip_prefix("::")
        .filter(|t| t.starts_with('<'))
        .unwrap_or(text);
    let (open, close) = match text.chars().next() {
        Some('<') => ('<', '>'),
        Some('[') => ('[', ']'),
        _ => return text,
    };
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return &text[at + 1..];
            }
        }
    }
    text
}

/// A reference that ends at `column` is a call: `(` or a closure's `{`
/// follows the name, with type arguments between them or none. A function passed as a value
/// (`map_err(fail)`, `invoke(cli)`) is a reference the index lists and no
/// call.
fn is_call(line: &str, column: usize, encoding: PositionEncoding) -> bool {
    byte_at(line, column, encoding).is_some_and(|at| {
        // `f { … }` passes a closure to `f` in Kotlin and Swift; a
        // function's name before `{` is nothing else.
        past_generics(line[at..].trim_start())
            .trim_start()
            .starts_with(['(', '{'])
    })
}

/// Compares the graph with the index. `prefix` is the folder of the index's
/// root inside the graph's root, empty when both are the same folder;
/// `source` is the index's root on disk, read to tell a call from another
/// reference when the index does not carry the text.
#[must_use]
pub fn compare(index: &Index, graph: &Graph, prefix: &str, source: &Path) -> Score {
    let nodes = Nodes::new(graph);
    let (function, ambiguous) = functions(index, &nodes, prefix);
    let by_descriptor = by_descriptor(&function);
    let mut score = Score {
        duplicates: ambiguous.len(),
        ..Score::default()
    };
    let mut owner: HashMap<&str, (String, i32)> = HashMap::new();
    for doc in &index.documents {
        let file = format!("{prefix}{}", doc.relative_path);
        let text = if doc.text.is_empty() {
            std::fs::read_to_string(source.join(&doc.relative_path)).ok()
        } else {
            Some(doc.text.clone())
        };
        let lines: Vec<&str> = text
            .as_deref()
            .map_or_else(Vec::new, |t| t.lines().collect());
        let encoding = doc
            .position_encoding
            .enum_value_or(PositionEncoding::UnspecifiedPositionEncoding);
        // The definitions here that span a body: a function, or a static or
        // a constant whose value may call one.
        let mut bodies: Vec<(Span, &str)> = Vec::new();
        for occ in &doc.occurrences {
            if occ.symbol_roles & DEFINITION != 0
                && is_term(&occ.symbol)
                && let Some(body) = body(occ)
                && let Some(((line, _), _)) = place(occ)
            {
                bodies.push((body, &occ.symbol));
                owner
                    .entry(&occ.symbol)
                    .or_insert_with(|| (file.clone(), line));
            }
        }
        for occ in &doc.occurrences {
            if occ.symbol_roles & DEFINITION != 0 {
                continue;
            }
            let callee = callee_of(&occ.symbol, &function, &by_descriptor);
            let (Some(callee), Some((start, (end_line, end)))) = (callee, place(occ)) else {
                continue;
            };
            if text.is_none() {
                *score.unmapped.entry("unread file").or_default() += 1;
            } else if !usize::try_from(end_line)
                .ok()
                .and_then(|row| lines.get(row))
                .zip(usize::try_from(end).ok())
                .is_some_and(|(line, column)| is_call(line, column, encoding))
            {
                *score.unmapped.entry("not a call").or_default() += 1;
                continue;
            }
            // The innermost body around the reference starts last.
            let Some((_, holder)) = bodies
                .iter()
                .filter(|((from, to), _)| *from <= start && start <= *to)
                .max_by_key(|((from, _), _)| *from)
            else {
                continue;
            };
            let (holder_file, holder_line) = &owner[holder];
            let a = nodes.at(holder_file, *holder_line);
            let b = nodes.at(&callee.0, callee.1);
            if [&a, &b]
                .iter()
                .any(|n| n.as_ref().is_some_and(|id| ambiguous.contains(id)))
            {
                continue;
            }
            match (a, b) {
                (Some(a), Some(b)) if a != b => {
                    let place = format!("{file}:{}", start.0 + 1);
                    score.place.entry((a.clone(), b.clone())).or_insert(place);
                    score.truth.insert((a, b));
                }
                (None, _) => score.unplaced("caller", holder, &owner[holder]),
                (_, None) => score.unplaced("callee", &occ.symbol, callee),
                _ => *score.unmapped.entry("self").or_default() += 1,
            }
        }
    }
    let callees: HashSet<String> = function
        .values()
        .filter_map(|(file, line)| nodes.at(file, *line))
        .filter(|id| !ambiguous.contains(id))
        .collect();
    let holders: HashSet<String> = owner
        .values()
        .filter_map(|(file, line)| nodes.at(file, *line))
        .collect();
    score.add_ours(graph_pairs(
        index, graph, prefix, &callees, &holders, &ambiguous,
    ));
    score
}

/// The graph's `calls` from a file the index covers to a function it knows.
/// A call from a function the index keeps local (a closure in a constant, a
/// nested function) counts from the nearest definition around it that the
/// index names, as the index counts it.
fn graph_pairs(
    index: &Index,
    graph: &Graph,
    prefix: &str,
    callees: &HashSet<String>,
    holders: &HashSet<String>,
    ambiguous: &HashSet<String>,
) -> Vec<(Pair, Option<Via>)> {
    let parent: HashMap<&str, &str> = graph
        .edges
        .iter()
        .filter(|e| e.relation == "contains")
        .map(|e| (e.target.as_str(), e.source.as_str()))
        .collect();
    let lift = |id: &str| -> String {
        let mut at = id;
        while !holders.contains(at) {
            match parent.get(at) {
                Some(up) => at = up,
                None => return id.to_owned(),
            }
        }
        at.to_owned()
    };
    let files: HashSet<String> = index
        .documents
        .iter()
        .map(|d| format!("{prefix}{}", d.relative_path))
        .collect();
    let file_of: HashMap<&str, &str> = graph
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.file.as_str()))
        .collect();
    graph
        .edges
        .iter()
        .filter(|edge| {
            edge.relation == "calls"
                && file_of
                    .get(edge.source.as_str())
                    .is_some_and(|f| files.contains(*f))
                && !ambiguous.contains(&edge.source)
        })
        .filter_map(|edge| {
            let target = if callees.contains(&edge.target) {
                edge.target.clone()
            } else {
                constructor_of(&edge.target, callees)?
            };
            let source = lift(&edge.source);
            // A call from no function the index knows, such as one at the
            // top of a file or in an anonymous callback there, has no pair
            // in the index to be checked against.
            (source != target && holders.contains(&source)).then_some(((source, target), edge.via))
        })
        .collect()
}

/// The constructor a graph's `new Foo()` or `Foo()` reaches: the graph links
/// it to the type, an index to the constructor the type declares.
fn constructor_of(target: &str, callees: &HashSet<String>) -> Option<String> {
    ["constructor", "__init__"]
        .iter()
        .map(|name| format!("{target}::{name}"))
        .find(|id| callees.contains(id))
}

#[cfg(test)]
mod tests {
    use loomgraph::graph::{Edge, Graph, Node};
    use scip::types::{Document, Index, Occurrence};

    use super::compare;

    fn occurrence(symbol: &str, range: &[i32], enclosing: &[i32], roles: i32) -> Occurrence {
        Occurrence {
            symbol: symbol.to_owned(),
            range: range.to_vec(),
            enclosing_range: enclosing.to_vec(),
            symbol_roles: roles,
            ..Occurrence::default()
        }
    }

    fn node(name: &str, line: u32) -> Node {
        Node {
            id: format!("src/lib.rs::{name}"),
            label: name.to_owned(),
            kind: "function".to_owned(),
            file: "src/lib.rs".to_owned(),
            line,
        }
    }

    fn calls(from: &str, to: &str) -> Edge {
        Edge {
            source: format!("src/lib.rs::{from}"),
            target: format!("src/lib.rs::{to}"),
            relation: "calls".to_owned(),
            file: "src/lib.rs".to_owned(),
            line: 0,
            via: None,
        }
    }

    /// `f` calls `g` and passes it as a value, and `CACHE`'s value calls
    /// `g` too; the graph has `f -> g` right, `g -> f` wrong and misses
    /// `CACHE -> g`.
    #[test]
    fn pairs_come_from_the_innermost_body_around_a_reference() {
        let f = "rust-analyzer cargo x 0.1.0 f().";
        let g = "rust-analyzer cargo x 0.1.0 g().";
        let cache = "rust-analyzer cargo x 0.1.0 CACHE.";
        let index = Index {
            documents: vec![Document {
                relative_path: "src/lib.rs".to_owned(),
                text: [
                    "fn f() {",
                    "    g(a); h(g);",
                    "}",
                    "",
                    "fn g() {",
                    "}",
                    "",
                    "",
                    "static CACHE: X = g::<u8>();",
                ]
                .join("\n"),
                occurrences: vec![
                    occurrence(f, &[0, 3, 4], &[0, 0, 2, 1], 1),
                    occurrence(g, &[1, 4, 5], &[], 0),
                    occurrence("local 0", &[1, 8, 9], &[], 0),
                    occurrence(g, &[4, 3, 4], &[4, 0, 6, 1], 1),
                    occurrence(cache, &[8, 7, 12], &[8, 0, 8, 30], 1),
                    occurrence(g, &[8, 18, 19], &[], 0),
                    occurrence(g, &[1, 12, 13], &[], 0),
                ],
                ..Document::default()
            }],
            ..Index::default()
        };
        let graph = Graph {
            format: 1,
            nodes: vec![node("f", 1), node("g", 5), node("CACHE", 9)],
            edges: vec![calls("f", "g"), calls("g", "f")],
        };
        let score = compare(&index, &graph, "", std::path::Path::new("."));
        let pair = |a: &str, b: &str| (format!("src/lib.rs::{a}"), format!("src/lib.rs::{b}"));
        assert_eq!(
            score.truth.iter().cloned().collect::<Vec<_>>(),
            [pair("CACHE", "g"), pair("f", "g")]
        );
        assert_eq!(score.both(), 1);
        assert!((score.precision() - 0.5).abs() < 1e-9);
        assert!((score.recall() - 0.5).abs() < 1e-9);
        assert_eq!(score.unmapped.get("not a call"), Some(&1));
    }
}

#[cfg(test)]
mod python {
    use loomgraph::graph::{Edge, Graph, Node};
    use scip::types::{Document, Index, Occurrence};

    use super::compare;

    fn node(id: &str, kind: &str, line: u32) -> Node {
        Node {
            id: format!("a.py::{id}"),
            label: id.to_owned(),
            kind: kind.to_owned(),
            file: "a.py".to_owned(),
            line,
        }
    }

    /// `Foo()` names the class in the index and calls its `__init__`;
    /// `isinstance(x, Foo)` names it too and calls nothing.
    #[test]
    fn a_class_called_is_a_call_of_its_init() {
        let foo = "scip-python python x 1 `a`/Foo#";
        let init = "scip-python python x 1 `a`/Foo#__init__().";
        let f = "scip-python python x 1 `a`/f().";
        let occ = |symbol: &str, range: &[i32], enclosing: &[i32], roles: i32| Occurrence {
            symbol: symbol.to_owned(),
            range: range.to_vec(),
            enclosing_range: enclosing.to_vec(),
            symbol_roles: roles,
            ..Occurrence::default()
        };
        let index = Index {
            documents: vec![Document {
                relative_path: "a.py".to_owned(),
                text: [
                    "class Foo:",
                    "    def __init__(self):",
                    "        pass",
                    "def f(x):",
                    "    isinstance(x, Foo)",
                    "    return Foo()",
                ]
                .join("\n"),
                occurrences: vec![
                    occ(foo, &[0, 6, 9], &[0, 0, 2, 12], 1),
                    occ(init, &[1, 8, 16], &[1, 4, 2, 12], 1),
                    occ(f, &[3, 4, 5], &[3, 0, 5, 16], 1),
                    occ(foo, &[4, 18, 21], &[], 0),
                    occ(foo, &[5, 11, 14], &[], 0),
                ],
                ..Document::default()
            }],
            ..Index::default()
        };
        let graph = Graph {
            format: 1,
            nodes: vec![
                node("Foo", "class", 1),
                node("Foo::__init__", "method", 2),
                node("f", "function", 4),
            ],
            edges: vec![Edge {
                source: "a.py::f".to_owned(),
                target: "a.py::Foo".to_owned(),
                relation: "calls".to_owned(),
                file: "a.py".to_owned(),
                line: 6,
                via: None,
            }],
        };
        let score = compare(&index, &graph, "", std::path::Path::new("."));
        let pair = ("a.py::f".to_owned(), "a.py::Foo::__init__".to_owned());
        assert_eq!(score.truth.iter().collect::<Vec<_>>(), [&pair]);
        assert_eq!(score.both(), 1);
        assert_eq!(score.unmapped.get("not a call"), Some(&1));
    }
}

#[cfg(test)]
mod typed {
    use scip::types::occurrence::{Typed_enclosing_range, Typed_range};
    use scip::types::{MultiLineRange, Occurrence, SingleLineRange};

    use super::{body, place};

    /// scip-go 0.2 writes the typed ranges and leaves the numbers empty.
    #[test]
    fn typed_ranges_read_as_the_numbers() {
        let occ = Occurrence {
            typed_range: Some(Typed_range::SingleLineRange(SingleLineRange {
                line: 4,
                start_character: 5,
                end_character: 9,
                ..SingleLineRange::default()
            })),
            typed_enclosing_range: Some(Typed_enclosing_range::MultiLineEnclosingRange(
                MultiLineRange {
                    start_line: 3,
                    start_character: 0,
                    end_line: 7,
                    end_character: 1,
                    ..MultiLineRange::default()
                },
            )),
            ..Occurrence::default()
        };
        assert_eq!(place(&occ), Some(((4, 5), (4, 9))));
        assert_eq!(body(&occ), Some(((3, 0), (7, 1))));
    }
}
