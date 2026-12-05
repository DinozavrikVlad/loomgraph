//! What a Scala file holds beyond its query: the names its `import`s
//! bring in, which a query can't take apart.

use tree_sitter::Node;

use crate::extract::{Import, line_of};

/// Each name a Scala `import` brings in: `import a.b.C` is `a.b.C`,
/// `import a.b.{C => D, E}` is `a.b.C` as `D` and `a.b.E`, and a wildcard
/// (`a.b._`, `a.b.*`) is `a.b` with the alias `*`. A selector that hides a
/// name (`C => _`) or takes givens brings in nothing to link.
pub(crate) fn imports(root: Node, source: &[u8]) -> Vec<Import> {
    let mut found = vec![];
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() != "import_declaration" {
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
            continue;
        }
        let text = node.utf8_text(source).unwrap_or_default();
        let text = text.trim_start().strip_prefix("import").unwrap_or(text);
        for clause in top_level(text, ',') {
            let clause: String = clause.split_whitespace().collect::<Vec<_>>().join(" ");
            let (prefix, selectors) = match clause.split_once('{') {
                Some((head, rest)) => (
                    head.trim().trim_end_matches('.').to_owned(),
                    rest.trim_end_matches('}')
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .collect(),
                ),
                None => match clause.rsplit_once('.') {
                    Some((head, last)) => (head.trim().to_owned(), vec![last.trim().to_owned()]),
                    None => continue,
                },
            };
            let prefix = prefix.strip_prefix("_root_.").unwrap_or(&prefix);
            for selector in selectors {
                let (name, alias) = match selector
                    .split_once("=>")
                    .or_else(|| selector.split_once(" as "))
                {
                    Some((name, alias)) => (name.trim(), Some(alias.trim())),
                    None => (selector.as_str(), None),
                };
                let (path, alias) = match (name, alias) {
                    ("_" | "*", _) => (prefix.to_owned(), Some("*".to_owned())),
                    (_, Some("_")) => continue,
                    (n, _) if n.is_empty() || n.starts_with("given") => continue,
                    (n, alias) => (format!("{prefix}.{n}"), alias.map(str::to_owned)),
                };
                found.push(Import {
                    path,
                    alias,
                    line: line_of(node),
                    ..Import::default()
                });
            }
        }
    }
    found.sort_by_key(|i| i.line);
    found
}

/// The parts of `text` between each `sep` outside braces.
fn top_level(text: &str, sep: char) -> Vec<&str> {
    let mut parts = vec![];
    let (mut depth, mut start) = (0_i32, 0);
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            c if c == sep && depth == 0 => {
                parts.push(&text[start..at]);
                start = at + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}
