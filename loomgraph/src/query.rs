//! Answers a question in words with the part of the graph around the nodes
//! whose names match it.
//!
//! Each node is scored by how many of the question's words its name holds,
//! weighted by how rare each word is in the graph; its owner, the comment
//! above it and its path count for less. The best nodes are the seeds, the graph is walked a few
//! steps from them, and what was found is listed best first.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

use serde::Serialize;

use crate::graph::{Edge, Graph, Node};

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Steps walked from the seeds.
    pub depth: usize,
    /// About how many tokens the text answer may take.
    pub budget: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            depth: 2,
            budget: 2000,
        }
    }
}

/// Words a question is made of that name nothing.
const STOPWORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "do", "does", "for", "from", "get",
    "has", "have", "how", "in", "is", "it", "of", "on", "or", "the", "this", "to", "uses", "use",
    "what", "when", "where", "which", "who", "why", "with",
];

/// Russian, for questions asked of Russian documents: one word a line.
const STOPWORDS_RU: &str = include_str!("stopwords-ru.txt");

/// A word a question is made of that names nothing, in English or Russian.
#[must_use]
pub fn is_stopword(word: &str) -> bool {
    STOPWORDS.contains(&word) || STOPWORDS_RU.lines().any(|w| w == word)
}

/// The lower-case words of an identifier or a path: `SellerClient`,
/// `seller_client` and `seller-client.ts` all give `seller`, `client`.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut word = String::new();
    let mut prev: Option<char> = None;
    let chars: Vec<char> = text.chars().collect();
    for (at, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            prev = None;
            continue;
        }
        let next_lower = chars.get(at + 1).is_some_and(|n| n.is_lowercase());
        let boundary = prev.is_some_and(|p| {
            (p.is_lowercase() && c.is_uppercase())
                || (p.is_uppercase() && c.is_uppercase() && next_lower)
                || (p.is_alphabetic() != c.is_alphabetic())
        });
        if boundary && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
        word.extend(c.to_lowercase());
        prev = Some(c);
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// An identifier with case and separators dropped: `Seller_Client` →
/// `sellerclient`.
fn squash(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// What a node offers to be matched on.
struct Fields<'g> {
    name: Vec<String>,
    name_squashed: String,
    owner: Vec<String>,
    path: Vec<String>,
    /// The words of the comment above a definition. A word found only
    /// there weighs 0.4 of a name's: between the owner and the path
    /// (measured on 22 questions in words: 27 places of 70 shown, 32).
    doc: &'g [String],
    test: bool,
    /// A file named like the question is a broader answer than a
    /// definition named like it, so it ranks just below on a tie. A heading
    /// is prose and shares the question's plain words, so it ranks well
    /// below code: at 1.0 headings pushed the code a question asked about
    /// out of the answer (measured on 22 questions, 3 of them lost).
    weight: f64,
}

fn fields(node: &Node) -> Fields<'_> {
    let (owner, name) = match node.kind.as_str() {
        "file" | "package" | "module" | "section" => ("", node.label.as_str()),
        _ => node.label.rsplit_once("::").unwrap_or(("", &node.label)),
    };
    let name = name
        .split('.')
        .next()
        .filter(|_| node.kind == "file")
        .unwrap_or(name);
    let path = if node.file.is_empty() {
        &node.id
    } else {
        &node.file
    };
    Fields {
        name: words(name),
        name_squashed: squash(name),
        owner: words(owner),
        path: words(path),
        doc: &node.words,
        test: is_test(path),
        weight: match node.kind.as_str() {
            "file" => 0.9,
            "section" => 0.3,
            _ => 1.0,
        },
    }
}

fn is_test(path: &str) -> bool {
    let p = path.to_lowercase();
    p.contains("/tests/")
        || p.starts_with("tests/")
        || p.contains("/test/")
        || p.contains("_test.")
        || p.contains(".test.")
        || p.contains(".spec.")
        || p.rsplit('/').next().is_some_and(|f| f.starts_with("test_"))
}

/// Two words are the same name when they are equal or one is the other
/// with an ending: `requisite` and `requisites`, `store` and `storage` don't.
/// A Russian word changes its ending rather than adding one, so two
/// non-ASCII words also match when they differ only in the last two letters,
/// as one noun does in two cases.
fn close(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if short.len() >= 4 && long.starts_with(short) && long.len() - short.len() <= 3 {
        return true;
    }
    if short.is_ascii() || long.is_ascii() {
        return false;
    }
    let stem = short
        .chars()
        .zip(long.chars())
        .take_while(|(x, y)| x == y)
        .count();
    stem >= 4 && short.chars().count() - stem <= 2 && long.chars().count() - stem <= 2
}

#[derive(Debug, Serialize)]
pub struct Answer {
    /// The words that matched any node.
    pub terms: Vec<String>,
    /// Indices into the graph's nodes, best first.
    #[serde(skip)]
    pub seeds: Vec<usize>,
    /// Every node found, best first.
    #[serde(skip)]
    pub found: Vec<usize>,
    #[serde(skip)]
    pub scores: HashMap<usize, f64>,
}

/// The question's words that match anything, each matching node's score,
/// and the best node by name for each word.
struct Scored {
    terms: Vec<String>,
    scores: HashMap<usize, f64>,
    best_per_term: Vec<(f64, usize)>,
}

fn score(graph: &Graph, question: &str) -> Scored {
    let asked: Vec<String> = question
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let squashed: HashSet<String> = asked
        .iter()
        .map(|w| squash(w))
        .filter(|w| w.len() >= 3)
        .collect();
    let mut terms: Vec<String> = vec![];
    for w in &asked {
        for t in words(w) {
            if t.chars().count() >= 2 && !is_stopword(&t) && !terms.contains(&t) {
                terms.push(t);
            }
        }
    }
    let wants_tests = terms.iter().any(|t| t.starts_with("test"));
    let fields: Vec<Fields> = graph.nodes.iter().map(fields).collect();
    // How many nodes each term matches, for its weight.
    let mut df: HashMap<String, usize> = HashMap::new();
    for f in &fields {
        for t in &terms {
            if f.name
                .iter()
                .chain(&f.path)
                .chain(f.doc)
                .any(|w| w == t || close(w, t))
            {
                *df.entry(t.clone()).or_default() += 1;
            }
        }
    }
    let terms: Vec<String> = terms
        .into_iter()
        .filter(|t| df.contains_key(t.as_str()))
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "node counts are far below 2^52")]
    let idf = |t: &str| (1.0 + graph.nodes.len() as f64 / (1.0 + df[t] as f64)).ln();
    let mut scores: HashMap<usize, f64> = HashMap::new();
    let mut best_per_term: Vec<(f64, usize)> = vec![(0.0, usize::MAX); terms.len()];
    for (i, f) in fields.iter().enumerate() {
        let mut score = 0.0;
        let mut matched = 0;
        for (ti, t) in terms.iter().enumerate() {
            let w = idf(t);
            let hit = if f.name.iter().any(|n| n == t) {
                w
            } else if f.name.iter().any(|n| close(n, t)) {
                0.8 * w
            } else if f.owner.iter().any(|n| n == t || close(n, t)) {
                0.5 * w
            } else if f.doc.iter().any(|n| n == t || close(n, t)) {
                0.4 * w
            } else if f.path.iter().any(|n| n == t || close(n, t)) {
                0.3 * w
            } else {
                0.0
            };
            if hit > 0.0 {
                matched += 1;
                score += hit;
                if f.name.iter().any(|n| n == t || close(n, t)) && hit > best_per_term[ti].0 {
                    best_per_term[ti] = (hit, i);
                }
            }
        }
        if score == 0.0 {
            continue;
        }
        if squashed.contains(&f.name_squashed) {
            // The question spells the name out: `SellerClient`.
            score += 10.0;
        }
        #[expect(clippy::cast_precision_loss, reason = "a handful of terms")]
        let coverage = f64::from(matched) / terms.len() as f64;
        score *= (1.0 + coverage) * f.weight;
        if f.test && !wants_tests {
            score *= 0.5;
        }
        scores.insert(i, score);
    }
    Scored {
        terms,
        scores,
        best_per_term,
    }
}

#[must_use]
pub fn query(graph: &Graph, question: &str, options: Options) -> Answer {
    let Scored {
        terms,
        scores,
        best_per_term,
    } = score(graph, question);
    let mut ranked: Vec<usize> = scores.keys().copied().collect();
    ranked.sort_by(|a, b| {
        scores[b]
            .total_cmp(&scores[a])
            .then(graph.nodes[*a].id.cmp(&graph.nodes[*b].id))
    });
    let top = ranked.first().map_or(0.0, |i| scores[i]);
    let mut seeds: Vec<usize> = ranked
        .iter()
        .copied()
        .take_while(|i| scores[i] >= top * 0.25)
        .take(6)
        .collect();
    for &(s, i) in &best_per_term {
        if s > 0.0 && !seeds.contains(&i) && seeds.len() < 10 {
            seeds.push(i);
        }
    }
    seeds.sort_by(|a, b| {
        scores[b]
            .total_cmp(&scores[a])
            .then(graph.nodes[*a].id.cmp(&graph.nodes[*b].id))
    });
    let seed_scores: Vec<f64> = seeds
        .iter()
        .map(|i| scores.get(i).copied().unwrap_or(0.0))
        .collect();
    let (distance, reach) = walk(graph, &seeds, &seed_scores, options.depth);
    let mut found: Vec<usize> = distance.keys().copied().collect();
    let degree = degrees(graph);
    found.sort_by(|a, b| {
        let seed = |i: &usize| !seeds.contains(i);
        let score = |i: &usize| {
            let own = scores.get(i).copied().unwrap_or(0.0);
            own.max(reach.get(i).copied().unwrap_or(0.0))
        };
        seed(a)
            .cmp(&seed(b))
            .then(score(b).total_cmp(&score(a)))
            .then(distance[a].cmp(&distance[b]))
            .then(degree[*b].cmp(&degree[*a]))
            .then(graph.nodes[*a].id.cmp(&graph.nodes[*b].id))
    });
    if let Some(at) = found.iter().position(|i| !seeds.contains(i)) {
        found[..at].sort_by_key(|i| seeds.iter().position(|s| s == i));
    }
    Answer {
        terms,
        seeds,
        found,
        scores,
    }
}

fn degrees(graph: &Graph) -> Vec<usize> {
    let index = graph.index();
    let mut degree = vec![0; graph.nodes.len()];
    for e in &graph.edges {
        for end in [&e.source, &e.target] {
            if let Some(&i) = index.get(end.as_str()) {
                degree[i] += 1;
            }
        }
    }
    degree
}

/// The degree from which a node is a hub: more edges than 99% of the
/// graph, and at least 50.
pub(crate) fn hub_limit(degree: &[usize]) -> usize {
    let mut sorted = degree.to_vec();
    sorted.sort_unstable();
    let p99 = sorted.get(sorted.len() * 99 / 100).copied().unwrap_or(0);
    p99.max(50)
}

/// What a node one step from a seed takes of the seed's score, when its
/// own is lower: the code next to what the question names ranks above a
/// node elsewhere that shares one plain word with it. Measured on 22
/// questions: 0.15 to 0.25 all gained, more pulled in a strong seed's
/// whole neighborhood; passed on a second step it lost places.
const NEAR_SEED: f64 = 0.2;

/// The steps from the nearest seed to each node within `depth`, and the
/// score a node one step from a seed takes from it (`NEAR_SEED`). A hub (a
/// node with more edges than 99% of the graph, and at least 50) is reached
/// but not walked through, unless it is a seed: through a hub everything is
/// two steps from everything.
///
/// A model's `about` link is walked only from a seed section to its code.
/// Walked back from code, or on from a section the walk only passed, it
/// brought in so many sections and other code that the code asked about
/// fell out of the answer.
fn walk(
    graph: &Graph,
    seeds: &[usize],
    seed_scores: &[f64],
    depth: usize,
) -> (HashMap<usize, usize>, HashMap<usize, f64>) {
    let index = graph.index();
    let mut adjacent: Vec<Vec<usize>> = vec![vec![]; graph.nodes.len()];
    let mut about: Vec<Vec<usize>> = vec![vec![]; graph.nodes.len()];
    for e in &graph.edges {
        if let (Some(&s), Some(&t)) = (index.get(e.source.as_str()), index.get(e.target.as_str())) {
            if e.relation == crate::about::RELATION {
                about[s].push(t);
            } else {
                adjacent[s].push(t);
                adjacent[t].push(s);
            }
        }
    }
    for list in &mut adjacent {
        list.sort_unstable();
        list.dedup();
    }
    let degree: Vec<usize> = adjacent.iter().map(Vec::len).collect();
    let hub = hub_limit(&degree);
    let mut distance: HashMap<usize, usize> = seeds.iter().map(|&s| (s, 0)).collect();
    let mut reach: HashMap<usize, f64> = HashMap::new();
    let mut queue: VecDeque<usize> = seeds.iter().copied().collect();
    while let Some(n) = queue.pop_front() {
        let d = distance[&n];
        if d >= depth || (d > 0 && adjacent[n].len() >= hub) {
            continue;
        }
        let from_seed: &[usize] = if d == 0 { &about[n] } else { &[] };
        let passed = if d == 0 {
            seed_scores[seeds.iter().position(|&s| s == n).unwrap_or(0)] * NEAR_SEED
        } else {
            0.0
        };
        for &m in adjacent[n].iter().chain(from_seed) {
            if let std::collections::hash_map::Entry::Vacant(v) = distance.entry(m) {
                v.insert(d + 1);
                queue.push_back(m);
            }
            if d == 0 && distance[&m] == 1 {
                let r = reach.entry(m).or_insert(0.0);
                *r = r.max(passed);
            }
        }
    }
    (distance, reach)
}

fn node_line(node: &Node) -> String {
    match (node.file.is_empty(), node.line) {
        (true, _) | (false, 0) => format!("NODE {} ({})", node.id, node.kind),
        (false, line) => format!("NODE {} ({}, L{line})", node.id, node.kind),
    }
}

/// The edges between shown nodes, those touching a seed first.
fn shown_edges<'g>(graph: &'g Graph, shown: &[usize], seeds: &[usize]) -> Vec<&'g Edge> {
    let ids: HashSet<&str> = shown.iter().map(|&i| graph.nodes[i].id.as_str()).collect();
    let seed_ids: BTreeSet<&str> = seeds.iter().map(|&i| graph.nodes[i].id.as_str()).collect();
    let mut edges: Vec<&Edge> = graph
        .edges
        .iter()
        .filter(|e| ids.contains(e.source.as_str()) && ids.contains(e.target.as_str()))
        .collect();
    edges.sort_by_key(|e| {
        !(seed_ids.contains(e.source.as_str()) || seed_ids.contains(e.target.as_str()))
    });
    edges
}

/// Says what `via` means, for an answer that shows one.
pub(crate) const VIA_LEGEND: &str = "A link's `via` is what it rests on, most certain first: type (of the value), path (a written qualifier), import, file, imported-file, folder, tree (the one definition by that name there).\n";

/// The answer as text for an agent, cut to about `budget` tokens. Nodes come
/// first, best first, then the edges between them.
#[must_use]
pub fn render(graph: &Graph, answer: &Answer, graph_name: &str, budget: usize) -> String {
    let chars = budget.saturating_mul(3);
    let mut header = format!(
        "Graph: {graph_name} ({} nodes, {} edges)",
        graph.nodes.len(),
        graph.edges.len()
    );
    if answer.seeds.is_empty() {
        let _ = write!(
            header,
            "\nNo node matches the question. Name a function, type or file as it is spelled in the code."
        );
        return header + "\n";
    }
    let mut seeds: Vec<&str> = vec![];
    for &i in &answer.seeds {
        let label = graph.nodes[i].label.as_str();
        if !seeds.contains(&label) {
            seeds.push(label);
        }
    }
    let _ = write!(
        header,
        " | Matched: {} | Seeds: {} | {} nodes found",
        answer.terms.join(", "),
        seeds.join(", "),
        answer.found.len()
    );
    let mut body = String::new();
    let mut shown = vec![];
    // Nodes take at most two thirds, so the edges between them still show.
    let node_chars = chars / 3 * 2;
    for &i in &answer.found {
        let line = node_line(&graph.nodes[i]);
        if !shown.is_empty() && body.len() + line.len() + 1 > node_chars {
            break;
        }
        body.push_str(&line);
        body.push('\n');
        shown.push(i);
    }
    let mut edges_cut = 0;
    let mut via_shown = false;
    let edges = shown_edges(graph, &shown, &answer.seeds);
    for (n, e) in edges.iter().enumerate() {
        let via = e
            .via
            .map_or_else(String::new, |v| format!(" (via {})", v.name()));
        let line = format!("EDGE {} --{}--> {}{via}\n", e.source, e.relation, e.target);
        if body.len() + line.len() > chars {
            edges_cut = edges.len() - n;
            break;
        }
        via_shown |= e.via.is_some();
        body.push_str(&line);
    }
    let cut = answer.found.len() - shown.len();
    if cut > 0 || edges_cut > 0 {
        let _ = write!(
            header,
            "\nShowing {} nodes; {cut} nodes and {edges_cut} edges cut by the budget of ~{budget} tokens (--budget).",
            shown.len()
        );
    }
    if via_shown {
        header.push('\n');
        header.push_str(VIA_LEGEND.trim_end());
    }
    format!("{header}\n\n{body}")
}

#[derive(Serialize)]
struct JsonAnswer<'g> {
    terms: &'g [String],
    seeds: Vec<&'g str>,
    nodes: Vec<&'g Node>,
    edges: Vec<&'g Edge>,
}

/// The whole answer as JSON, with no budget.
#[must_use]
pub fn render_json(graph: &Graph, answer: &Answer) -> String {
    let nodes: Vec<&Node> = answer.found.iter().map(|&i| &graph.nodes[i]).collect();
    let json = JsonAnswer {
        terms: &answer.terms,
        seeds: answer
            .seeds
            .iter()
            .map(|&i| graph.nodes[i].id.as_str())
            .collect(),
        edges: shown_edges(graph, &answer.found, &answer.seeds),
        nodes,
    };
    serde_json::to_string_pretty(&json).unwrap_or_default() + "\n"
}

#[cfg(test)]
mod tests {
    use super::{Options, close, query, words};
    use crate::about::RELATION as ABOUT;
    use crate::graph::{Edge, FORMAT, Graph, Node};

    /// A plan whose two sections a model linked to code: `Billing` to
    /// `invoice.rs`, `Storage` to `ledger.rs`.
    fn linked() -> Graph {
        let node = |id: &str, label: &str, kind: &str, file: &str| Node {
            id: id.into(),
            label: label.into(),
            kind: kind.into(),
            file: file.into(),
            line: 0,
            words: vec![],
        };
        let edge = |source: &str, relation: &str, target: &str| Edge {
            source: source.into(),
            target: target.into(),
            relation: relation.into(),
            file: String::new(),
            line: 0,
            via: None,
        };
        Graph {
            format: FORMAT,
            nodes: vec![
                node("docs/plan.md", "plan.md", "file", "docs/plan.md"),
                node("docs/plan.md#billing", "Billing", "section", "docs/plan.md"),
                node("docs/plan.md#storage", "Storage", "section", "docs/plan.md"),
                node("src/invoice.rs", "invoice.rs", "file", "src/invoice.rs"),
                node(
                    "src/invoice.rs::seller",
                    "seller",
                    "function",
                    "src/invoice.rs",
                ),
                node("src/ledger.rs", "ledger.rs", "file", "src/ledger.rs"),
            ],
            edges: vec![
                edge("docs/plan.md", "contains", "docs/plan.md#billing"),
                edge("docs/plan.md", "contains", "docs/plan.md#storage"),
                edge("docs/plan.md#billing", ABOUT, "src/invoice.rs"),
                edge("docs/plan.md#storage", ABOUT, "src/ledger.rs"),
                edge("src/invoice.rs", "contains", "src/invoice.rs::seller"),
            ],
        }
    }

    fn found(graph: &Graph, question: &str) -> Vec<String> {
        let answer = query(graph, question, Options::default());
        answer
            .found
            .iter()
            .map(|&i| graph.nodes[i].id.clone())
            .collect()
    }

    #[test]
    fn a_section_asked_about_leads_to_its_code() {
        let found = found(&linked(), "billing");
        assert!(
            found.contains(&"src/invoice.rs::seller".to_owned()),
            "{found:?}"
        );
    }

    #[test]
    fn code_asked_about_does_not_pull_in_the_sections_about_it() {
        let found = found(&linked(), "invoice");
        assert!(
            !found.contains(&"docs/plan.md#billing".to_owned()),
            "{found:?}"
        );
    }

    #[test]
    fn a_document_asked_about_does_not_pull_in_what_its_sections_are_about() {
        let found = found(&linked(), "plan");
        assert!(!found.contains(&"src/ledger.rs".to_owned()), "{found:?}");
    }

    /// `post` is called by the seed and matches nothing; `misc` matches
    /// one word only by its folder and is two steps away.
    #[test]
    fn a_neighbor_of_a_strong_seed_ranks_above_a_weak_match() {
        let node = |id: &str, label: &str, kind: &str, file: &str| Node {
            id: id.into(),
            label: label.into(),
            kind: kind.into(),
            file: file.into(),
            line: 0,
            words: vec![],
        };
        let edge = |source: &str, target: &str| Edge {
            source: source.into(),
            target: target.into(),
            relation: "calls".into(),
            file: String::new(),
            line: 0,
            via: None,
        };
        let graph = Graph {
            format: FORMAT,
            nodes: vec![
                node(
                    "src/billing.rs::invoice_seller",
                    "invoice_seller",
                    "function",
                    "src/billing.rs",
                ),
                node("src/ledger.rs::post", "post", "function", "src/ledger.rs"),
                node(
                    "src/invoice/misc.rs::tidy",
                    "tidy",
                    "function",
                    "src/invoice/misc.rs",
                ),
            ],
            edges: vec![
                edge("src/billing.rs::invoice_seller", "src/ledger.rs::post"),
                edge("src/ledger.rs::post", "src/invoice/misc.rs::tidy"),
            ],
        };
        assert_eq!(
            found(&graph, "invoice seller"),
            [
                "src/billing.rs::invoice_seller",
                "src/ledger.rs::post",
                "src/invoice/misc.rs::tidy"
            ]
        );
    }

    #[test]
    fn identifiers_split_into_words() {
        assert_eq!(words("SellerClient"), ["seller", "client"]);
        assert_eq!(words("company_requisites"), ["company", "requisites"]);
        assert_eq!(words("HTTPServer2"), ["http", "server", "2"]);
        assert_eq!(
            words("crates/shop24-web/src/order.rs"),
            ["crates", "shop", "24", "web", "src", "order", "rs"]
        );
    }

    #[test]
    fn endings_match_but_other_words_do_not() {
        assert!(close("requisite", "requisites"));
        assert!(!close("store", "storage"));
        assert!(!close("go", "gone"));
        assert!(close("сессию", "сессии"));
        assert!(close("проекты", "проектов"));
        assert!(!close("решает", "решение"));
    }
}
