//! What an Elixir file holds beyond its query: the modules it names with
//! `alias`, `import`, `require` and `use`, and one definition per function
//! however many clauses it has.

use std::collections::HashMap;

use tree_sitter::Node;

use crate::extract::{FileFacts, Import, line_of};

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

pub(crate) fn facts(root: Node, source: &[u8], out: &mut FileFacts) {
    merge_clauses(out);
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "call" {
            out.imports.extend(directive(node, source));
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out.imports.sort_by_key(|i| i.line);
}

/// `def f(0)` and `def f(n)` are one function: the first clause stands for
/// all, and what the others hold belongs to it.
fn merge_clauses(out: &mut FileFacts) {
    let mut first: HashMap<(Vec<String>, String, &str), usize> = HashMap::new();
    let mut at = vec![];
    let mut kept = vec![];
    for d in std::mem::take(&mut out.defs) {
        let key = (d.owners.clone(), d.name.clone(), d.kind.name());
        let next = kept.len();
        let index = *first.entry(key).or_insert(next);
        if index == next {
            kept.push(d);
        }
        at.push(index);
    }
    out.defs = kept;
    for c in out.calls.iter_mut().chain(&mut out.reads) {
        c.from = c.from.map(|f| at[f]);
    }
    for i in &mut out.imports {
        i.from = i.from.map(|f| at[f]);
    }
}

/// The modules an `alias`, `import`, `require` or `use` names. `alias
/// App.Helper, as: H` binds `H`; `alias App.{A, B}` binds `A` and `B`;
/// `import App.Format, only: [shout: 1]` brings in `shout` only, and with
/// no `only:` every function. A `require` or a `use` binds its own name.
fn directive(call: Node, source: &[u8]) -> Vec<Import> {
    let Some(target) = call.child_by_field_name("target") else {
        return vec![];
    };
    let kind = text(target, source);
    if !matches!(kind, "alias" | "import" | "require" | "use") {
        return vec![];
    }
    let Some(args) = call
        .named_children(&mut call.walk())
        .find(|c| c.kind() == "arguments")
    else {
        return vec![];
    };
    let Some(first) = args.named_child(0) else {
        return vec![];
    };
    let options = keywords(args, source);
    let paths: Vec<String> = match first.kind() {
        "alias" => vec![text(first, source).to_owned()],
        // `alias App.{A, B}`.
        "dot" => {
            let (Some(base), Some(tuple)) = (
                first.child_by_field_name("left"),
                first.child_by_field_name("right"),
            ) else {
                return vec![];
            };
            let mut cursor = tuple.walk();
            tuple
                .named_children(&mut cursor)
                .filter(|n| n.kind() == "alias")
                .map(|n| format!("{}.{}", text(base, source), text(n, source)))
                .collect()
        }
        _ => return vec![],
    };
    let import = |path: &String, alias: Option<String>, item: Option<String>| Import {
        path: path.clone(),
        alias,
        item,
        module_decl: false,
        run: false,
        from: None,
        nesting: 0,
        line: line_of(call),
    };
    let last = |p: &str| p.rsplit('.').next().unwrap_or(p).to_owned();
    match kind {
        "alias" => paths
            .iter()
            .map(|p| {
                let alias = options.get("as").cloned().unwrap_or_else(|| last(p));
                import(p, Some(alias), None)
            })
            .collect(),
        "import" => match only(args, source) {
            Some(names) => paths
                .iter()
                .flat_map(|p| {
                    names
                        .iter()
                        .map(|n| import(p, Some(n.clone()), Some(n.clone())))
                        .collect::<Vec<_>>()
                })
                .collect(),
            None => paths.iter().map(|p| import(p, None, None)).collect(),
        },
        _ => paths
            .iter()
            .map(|p| import(p, Some(p.clone()), None))
            .collect(),
    }
}

/// The options of a directive written as aliases: `as: H` gives `as` →
/// `H`.
fn keywords(args: Node, source: &[u8]) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let mut cursor = args.walk();
    for list in args
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "keywords")
    {
        let mut cursor = list.walk();
        for pair in list.named_children(&mut cursor) {
            if let (Some(key), Some(value)) = (
                pair.child_by_field_name("key"),
                pair.child_by_field_name("value"),
            ) && value.kind() == "alias"
            {
                let key = text(key, source).trim_end_matches([':', ' ']).to_owned();
                found.insert(key, text(value, source).to_owned());
            }
        }
    }
    found
}

/// The names `only: [shout: 1, trim: 2]` lets in.
fn only(args: Node, source: &[u8]) -> Option<Vec<String>> {
    let mut cursor = args.walk();
    let lists: Vec<Node> = args
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "keywords")
        .collect();
    for list in lists {
        let mut cursor = list.walk();
        for pair in list.named_children(&mut cursor) {
            let key = pair.child_by_field_name("key").map(|k| text(k, source));
            if key.map(|k| k.trim_end_matches([':', ' '])) != Some("only") {
                continue;
            }
            let value = pair.child_by_field_name("value")?;
            let mut names = vec![];
            let mut stack = vec![value];
            while let Some(n) = stack.pop() {
                if n.kind() == "keyword" {
                    names.push(text(n, source).trim_end_matches([':', ' ']).to_owned());
                }
                let mut cursor = n.walk();
                stack.extend(n.named_children(&mut cursor));
            }
            return Some(names);
        }
    }
    None
}
