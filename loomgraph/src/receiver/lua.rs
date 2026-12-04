//! Lua: no value has a declared type, so a call through a value is
//! followed only where the name is a table: one the file `require`s, a
//! global, or `self`. A local or a parameter holds a value of no known
//! type.

use tree_sitter::Node;

use crate::extract::Receiver;

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

/// What a name is bound to where it is read.
enum Bound {
    /// `local x = require("…")`: a module.
    Module,
    /// `local function f()` or `local f = function() end`.
    Function,
    /// Any other local, a parameter or a loop variable.
    Value,
}

/// What the call at `call` is made on. `Unknown` when it is a value of no
/// known type: a bare call of a local or a parameter, or a call through
/// one.
pub(super) fn of(call: Node, source: &[u8]) -> Receiver {
    let Some(callee) = call.child_by_field_name("name") else {
        return Receiver::Unchecked;
    };
    let name = match callee.kind() {
        "identifier" => callee,
        "dot_index_expression" | "method_index_expression" => {
            match callee.child_by_field_name("table") {
                Some(table) if table.kind() == "identifier" => table,
                _ => return Receiver::Unknown,
            }
        }
        _ => return Receiver::Unknown,
    };
    let bare = callee.kind() == "identifier";
    let word = text(name, source);
    if !bare && word == "self" {
        return Receiver::Unchecked;
    }
    match bound(name, word, source) {
        None | Some(Bound::Module) => Receiver::Unchecked,
        Some(Bound::Function) if bare => Receiver::Unchecked,
        Some(_) => Receiver::Unknown,
    }
}

/// How `name` is bound where `at` reads it: by a `local` before it in a
/// block around it, a parameter or a loop. `None` for a global.
fn bound(at: Node, name: &str, source: &[u8]) -> Option<Bound> {
    let mut child = at;
    while let Some(parent) = child.parent() {
        match parent.kind() {
            "block" | "chunk" => {
                let mut cursor = parent.walk();
                let before: Vec<Node> = parent
                    .named_children(&mut cursor)
                    .take_while(|s| s.start_byte() < child.start_byte())
                    .collect();
                if let Some(found) = before.iter().rev().find_map(|s| local(*s, name, source)) {
                    return Some(found);
                }
            }
            "function_declaration" | "function_definition" => {
                let params = parent.child_by_field_name("parameters");
                if params.is_some_and(|p| names(p, source).contains(&name)) {
                    return Some(Bound::Value);
                }
            }
            "for_statement" => {
                let clause = parent.child_by_field_name("clause");
                if clause.is_some_and(|c| names(c, source).contains(&name)) {
                    return Some(Bound::Value);
                }
            }
            _ => {}
        }
        child = parent;
    }
    None
}

/// What the statement `stmt` binds `name` to, if it declares it local.
fn local(stmt: Node, name: &str, source: &[u8]) -> Option<Bound> {
    match stmt.kind() {
        "function_declaration" => {
            let local = stmt.child(0).is_some_and(|c| c.kind() == "local");
            let named = stmt
                .child_by_field_name("name")
                .is_some_and(|n| n.kind() == "identifier" && text(n, source) == name);
            (local && named).then_some(Bound::Function)
        }
        "variable_declaration" => {
            let assignment = stmt
                .named_child(0)
                .filter(|a| a.kind() == "assignment_statement");
            let list = match assignment {
                Some(a) => a.named_child(0),
                None => stmt.named_child(0),
            }?;
            let at = names_of(list, source).iter().position(|n| *n == name)?;
            let value = assignment
                .and_then(|a| a.named_child(1))
                .and_then(|values| values.named_child(u32::try_from(at).ok()?));
            Some(match value {
                Some(v) if v.kind() == "function_definition" => Bound::Function,
                Some(v) if is_require(v, source) => Bound::Module,
                _ => Bound::Value,
            })
        }
        _ => None,
    }
}

fn is_require(value: Node, source: &[u8]) -> bool {
    value.kind() == "function_call"
        && value
            .child_by_field_name("name")
            .is_some_and(|n| n.kind() == "identifier" && text(n, source) == "require")
}

/// The identifiers directly in a list of names.
fn names_of<'s>(list: Node, source: &'s [u8]) -> Vec<&'s str> {
    let mut cursor = list.walk();
    list.named_children(&mut cursor)
        .filter(|n| n.kind() == "identifier")
        .map(|n| text(n, source))
        .collect()
}

/// The names a parameter list or a loop clause binds.
fn names<'s>(node: Node, source: &'s [u8]) -> Vec<&'s str> {
    if node.kind() == "parameters" {
        return names_of(node, source);
    }
    let mut found = vec![];
    let mut cursor = node.walk();
    for list in node
        .named_children(&mut cursor)
        .filter(|n| n.kind() == "variable_list")
    {
        found.extend(names_of(list, source));
    }
    if let Some(n) = node.child_by_field_name("name") {
        found.push(text(n, source));
    }
    found
}
