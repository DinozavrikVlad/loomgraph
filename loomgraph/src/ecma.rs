//! Constants of TypeScript and JavaScript whose names are not in capitals:
//! `export const stop = Symbol('stop')`, read bare or as `ns.stop`.
//!
//! A query can't tell a read of such a name from a local of the same name,
//! so the reads are found here. A name is read only where the file declares
//! it once: as its own top-level constant or as a named import. A file that
//! also declares it as a parameter or a local gives no read of it at all.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::extract::{Code, Hit, text};

/// Drops the constants that are modules, `const fs = require('fs')`, and
/// adds the reads of the file's own constants and imported names that are
/// not in capitals. Names in capitals are read by the query. An Astro
/// component's frontmatter runs on each render: its names not in capitals
/// are locals, not constants.
pub(crate) fn value_reads<'t>(
    root: Node<'t>,
    source: &Code<'t>,
    astro: bool,
    hits: &mut Vec<Hit<'t>>,
) {
    hits.retain(|h| {
        h.category != "definition.constant"
            || !(is_module(h.node, source)
                || is_variable(h, source)
                || (astro && !h.captures.get("name").is_some_and(|n| is_capitals(n))))
    });
    if astro {
        return;
    }
    let mut bare = BTreeSet::new();
    let mut modules = BTreeSet::new();
    for h in hits.iter() {
        match h.category.as_str() {
            "definition.constant" => bare.extend(h.captures.get("name").cloned()),
            "import" => match (h.captures.get("alias"), h.captures.get("item")) {
                (Some(alias), Some(_)) => {
                    bare.insert(alias.clone());
                }
                (Some(alias), None) => {
                    modules.insert(alias.clone());
                }
                _ => {}
            },
            _ => {}
        }
    }
    bare.retain(|n| !is_capitals(n));
    if bare.is_empty() && modules.is_empty() {
        return;
    }
    // One walk: how often each name of interest is declared, and where it
    // is read; the reads of a name declared more than once go after it.
    let mut declared: BTreeMap<&str, usize> = BTreeMap::new();
    let mut seen: Vec<(Node<'t>, Option<&str>, &str)> = vec![];
    walk(root, &mut |node| match node.kind() {
        "identifier"
        | "shorthand_property_identifier"
        | "shorthand_property_identifier_pattern" => {
            let name = text(node, source);
            if !bare.contains(name) && !modules.contains(name) {
                return;
            }
            if declares(node, source) {
                *declared.entry(name).or_default() += 1;
            } else if bare.contains(name) && !is_member_property(node, source) {
                seen.push((node, None, name));
            }
        }
        "member_expression" => {
            let (Some(object), Some(property)) = (
                node.child_by_field_name("object"),
                node.child_by_field_name("property"),
            ) else {
                return;
            };
            let (owner, name) = (text(object, source), text(property, source));
            if object.kind() == "identifier"
                && property.kind() == "property_identifier"
                && modules.contains(owner)
                && !is_capitals(name)
            {
                seen.push((node, Some(owner), name));
            }
        }
        _ => {}
    });
    let found: Vec<Hit> = seen
        .into_iter()
        .filter(|(_, owner, name)| declared.get(owner.unwrap_or(name)) == Some(&1))
        .map(|(node, owner, name)| read(node, owner, name))
        .collect();
    hits.extend(found);
}

fn read<'t>(node: Node<'t>, owner: Option<&str>, name: &str) -> Hit<'t> {
    let mut captures = BTreeMap::from([("name".to_owned(), name.to_owned())]);
    if let Some(owner) = owner {
        captures.insert("owner".to_owned(), owner.to_owned());
    }
    Hit {
        category: "reference.read".to_owned(),
        node,
        pattern: usize::MAX,
        captures,
        name_line: None,
    }
}

/// Visits `root` and every node under it, each before its children. With
/// a cursor, not recursion: a file can nest deeper than the stack goes.
fn walk<'t>(root: Node<'t>, visit: &mut impl FnMut(Node<'t>)) {
    let mut cursor = root.walk();
    loop {
        visit(cursor.node());
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

fn is_capitals(name: &str) -> bool {
    name.len() > 1
        && name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// `require('./x')` or `await import('./x')`: a module, bound by the import
/// it is, not a constant.
fn is_module(declarator: Node, source: &[u8]) -> bool {
    let mut value = declarator.child_by_field_name("value");
    if let Some(v) = value.filter(|v| v.kind() == "await_expression") {
        value = v.named_child(0);
    }
    value
        .filter(|v| v.kind() == "call_expression")
        .and_then(|v| v.child_by_field_name("function"))
        .is_some_and(|f| f.kind() == "import" || text(f, source) == "require")
}

/// A top-level `let` not in capitals: a variable the module changes.
fn is_variable<'t>(hit: &Hit<'t>, source: &Code<'t>) -> bool {
    !hit.captures.get("name").is_some_and(|n| is_capitals(n))
        && source
            .parent(hit.node)
            .is_some_and(|p| p.child(0).is_some_and(|k| text(k, source) == "let"))
}

/// `b` of `a.b` names a property, not the constant `b`.
fn is_member_property<'t>(node: Node<'t>, source: &Code<'t>) -> bool {
    source.parent(node).is_some_and(|p| {
        p.kind() == "member_expression" && p.child_by_field_name("property") == Some(node)
    })
}

/// Whether the name at `node` declares something: a variable, a function,
/// a class, a parameter, a name a pattern binds, an import.
fn declares<'t>(node: Node<'t>, source: &Code<'t>) -> bool {
    if node.kind() == "shorthand_property_identifier_pattern" {
        return true;
    }
    if node.kind() != "identifier" {
        return false;
    }
    let Some(parent) = source.parent(node) else {
        return false;
    };
    let field = |name: &str| parent.child_by_field_name(name) == Some(node);
    match parent.kind() {
        "variable_declarator"
        | "function_declaration"
        | "generator_function_declaration"
        | "function_expression"
        | "class_declaration"
        | "class" => field("name"),
        "required_parameter" | "optional_parameter" => field("pattern"),
        "arrow_function" | "catch_clause" => field("parameter"),
        "assignment_pattern" => field("left"),
        "pair_pattern" => field("value"),
        "for_in_statement" => field("left") && parent.child_by_field_name("kind").is_some(),
        "formal_parameters" | "array_pattern" | "rest_pattern" | "object_pattern"
        | "import_specifier" | "import_clause" | "namespace_import" => true,
        _ => false,
    }
}
