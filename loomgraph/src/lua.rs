//! What a Lua file holds beyond its query: the modules it `require`s, the
//! table it returns, and a type for each table its functions belong to.

use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::extract::{Def, DefKind, FileFacts, Import, line_of};

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

pub(crate) fn facts(root: Node, source: &[u8], out: &mut FileFacts) {
    let mut locals = BTreeSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "function_call" => {
                if let Some(import) = require(node, source) {
                    out.imports.push(import);
                }
            }
            "variable_declaration" => {
                locals.extend(declared(node, source));
            }
            _ => {}
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    out.imports.sort_by_key(|i| i.line);
    out.exports = returned(root, source);
    tables(root, source, &locals, out);
}

/// `local util = require("app.util")`: the module `app.util` under the
/// name `util`. A `require` whose value is not kept still runs the module,
/// whose global functions the file can then call.
fn require(call: Node, source: &[u8]) -> Option<Import> {
    let name = call.child_by_field_name("name")?;
    if name.kind() != "identifier" || text(name, source) != "require" {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let string = match args.kind() {
        "string" => args,
        _ => args.named_child(0).filter(|a| a.kind() == "string")?,
    };
    let path = string
        .child_by_field_name("content")
        .map_or("", |c| text(c, source));
    if path.is_empty() {
        return None;
    }
    Some(Import {
        path: path.to_owned(),
        alias: bound_to(call, source),
        item: None,
        module_decl: false,
        run: false,
        from: None,
        nesting: 0,
        line: line_of(call),
    })
}

/// The one name `value` is assigned to: `x` of `local x = value`.
fn bound_to(value: Node, source: &[u8]) -> Option<String> {
    let list = value.parent().filter(|p| p.kind() == "expression_list")?;
    if list.named_child_count() != 1 {
        return None;
    }
    let assignment = list
        .parent()
        .filter(|p| p.kind() == "assignment_statement")?;
    let mut cursor = assignment.walk();
    let names: Vec<Node> = assignment
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "variable_list")
        .flat_map(|l| {
            let mut cursor = l.walk();
            l.named_children(&mut cursor).collect::<Vec<_>>()
        })
        .collect();
    match names.as_slice() {
        [one] if one.kind() == "identifier" => Some(text(*one, source).to_owned()),
        _ => None,
    }
}

/// The names a `local` statement declares.
fn declared(node: Node, source: &[u8]) -> Vec<String> {
    let mut names = vec![];
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "identifier" => names.push(text(n, source).to_owned()),
            "variable_declaration" | "assignment_statement" | "variable_list" => {
                let mut cursor = n.walk();
                stack.extend(n.named_children(&mut cursor));
            }
            _ => {}
        }
    }
    names
}

/// `M` of a file that ends `return M`.
fn returned(root: Node, source: &[u8]) -> Option<String> {
    let mut cursor = root.walk();
    let last = root
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "comment")
        .last()
        .filter(|n| n.kind() == "return_statement")?;
    let values = last
        .named_child(0)
        .filter(|v| v.kind() == "expression_list")?;
    match (values.named_child_count(), values.named_child(0)) {
        (1, Some(v)) if v.kind() == "identifier" => Some(text(v, source).to_owned()),
        _ => None,
    }
}

/// A type for each table the file's functions belong to: `M` of
/// `function M.run()`. A `local` table other than the one the file
/// returns is seen only in the file, and so are its functions.
fn tables(root: Node, source: &[u8], locals: &BTreeSet<String>, out: &mut FileFacts) {
    let functions: BTreeSet<&str> = out
        .defs
        .iter()
        .filter(|d| d.owners.is_empty())
        .map(|d| d.name.as_str())
        .collect();
    let mut owners: BTreeMap<String, u32> = BTreeMap::new();
    for d in &out.defs {
        if let [table] = d.owners.as_slice()
            && !functions.contains(table.as_str())
        {
            let line = owners.entry(table.clone()).or_insert(d.line);
            *line = (*line).min(d.line);
        }
    }
    let bound = bindings(root, source);
    for (table, first) in owners {
        let private = locals.contains(&table) && out.exports.as_ref() != Some(&table);
        for d in out.defs.iter_mut().filter(|d| d.owners == [table.clone()]) {
            d.private |= private;
        }
        out.defs.push(Def {
            line: bound.get(&table).copied().unwrap_or(first),
            name: table,
            kind: DefKind::Type,
            owners: vec![],
            returns: None,
            extends: None,
            block: None,
            params: None,
            private,
            doc: vec![],
        });
    }
}

/// The line each name is first assigned on at the top of the file.
fn bindings(root: Node, source: &[u8]) -> BTreeMap<String, u32> {
    let mut found = BTreeMap::new();
    let mut cursor = root.walk();
    for stmt in root.named_children(&mut cursor) {
        if matches!(stmt.kind(), "variable_declaration" | "assignment_statement") {
            for name in declared(stmt, source) {
                found.entry(name).or_insert(line_of(stmt));
            }
        }
    }
    found
}
