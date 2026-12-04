//! What a Zig file holds beyond its query: the files and packages it
//! `@import`s and the names it takes from them, the fields of its
//! containers, and which functions are not `pub`, seen only in the file.

use std::collections::HashMap;

use tree_sitter::Node;

use crate::extract::{FileFacts, Import, line_of};

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

pub(crate) fn facts(root: Node, source: &[u8], out: &mut FileFacts) {
    out.fields = crate::receiver::zig_fields(root, source);
    let mut paths: HashMap<String, String> = HashMap::new();
    let mut stack = vec![root];
    let mut found = vec![];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "variable_declaration" => {
                if let Some(import) = import(node, source, &paths) {
                    if import.item.is_none()
                        && let Some(alias) = &import.alias
                    {
                        paths.insert(alias.clone(), import.path.clone());
                    }
                    found.push(import);
                }
            }
            "function_declaration" => private(node, source, out),
            "using_namespace_declaration" => {
                if let Some(path) = node.named_child(0).and_then(|b| imported(b, source)) {
                    found.push(new(path, None, None, node));
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let mut children: Vec<Node> = node.named_children(&mut cursor).collect();
        // In the order they are written, so an alias is known before a
        // declaration takes a name from it.
        children.reverse();
        stack.extend(children);
    }
    found.sort_by_key(|i| i.line);
    out.imports = found;
}

/// Marks the function at `node` private unless it is `pub` or `export`.
fn private(node: Node, source: &[u8], out: &mut FileFacts) {
    if node
        .child(0)
        .is_some_and(|c| matches!(c.kind(), "pub" | "export"))
    {
        return;
    }
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let (name, line) = (text(name, source), line_of(name));
    for d in out
        .defs
        .iter_mut()
        .filter(|d| d.name == name && d.line == line)
    {
        d.private = true;
    }
}

fn new(path: String, alias: Option<String>, item: Option<String>, at: Node) -> Import {
    Import {
        path,
        alias,
        item,
        module_decl: false,
        run: false,
        from: None,
        nesting: 0,
        line: line_of(at),
    }
}

/// `const util = @import("util.zig")`: the file under `util`. `const
/// Helper = @import("helper.zig").Helper` and `const trim = util.trim`:
/// the item `Helper`, `trim` taken from it.
fn import(decl: Node, source: &[u8], paths: &HashMap<String, String>) -> Option<Import> {
    let name = decl.named_child(0).filter(|n| n.kind() == "identifier")?;
    let value = decl.named_child(1)?;
    let alias = Some(text(name, source).to_owned());
    if let Some(path) = imported(value, source) {
        return Some(new(path, alias, None, decl));
    }
    if value.kind() != "field_expression" {
        return None;
    }
    let item = text(value.child_by_field_name("member")?, source).to_owned();
    let mut base = value.child_by_field_name("object")?;
    while base.kind() == "field_expression" {
        base = base.child_by_field_name("object")?;
    }
    let path = match base.kind() {
        "identifier" => paths.get(text(base, source))?.clone(),
        _ => imported(base, source)?,
    };
    Some(new(path, alias, Some(item), decl))
}

/// The path `@import("…")` names.
fn imported(node: Node, source: &[u8]) -> Option<String> {
    if node.kind() != "builtin_function" {
        return None;
    }
    let builtin = node.named_child(0)?;
    if text(builtin, source) != "@import" {
        return None;
    }
    let args = node.named_child(1)?;
    let string = args.named_child(0).filter(|s| s.kind() == "string")?;
    let content = string.named_child(0)?;
    Some(text(content, source).to_owned())
}
