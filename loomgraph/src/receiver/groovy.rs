//! Groovy: a value's type from its declaration (`Helper h`, a parameter, a
//! field of the class, a closure's typed parameter), from what builds it
//! (`new Helper()`, `def h = new Helper()`) or from what the method it
//! comes from returns. `def x` with no value that says, a closure's `it`
//! and an untyped parameter are of no known type.

use tree_sitter::Node;

use super::{MAX_DEPTH, result};
use crate::extract::{Code, Receiver, text, typed};

/// What the call at `call` is made on: the value before `.` or `?.`. A
/// bare `c(x)` where `c` is a local or a parameter calls a closure, which
/// no definition fits.
pub(super) fn of<'t>(call: Node<'t>, source: &Code<'t>) -> Receiver {
    let callee = match call.kind() {
        "method_invocation" => call.child_by_field_name("function"),
        "command_chain" => call.child_by_field_name("receiver"),
        _ => None,
    };
    let Some(callee) = callee else {
        return Receiver::Unchecked;
    };
    match callee.kind() {
        "field_access" | "safe_navigation_expression" | "safe_chain_dot_expression" => callee
            .child_by_field_name("object")
            .map_or(Receiver::Unchecked, |v| value(v, source, 0)),
        "identifier" if variable(callee, text(callee, source), source, 0).is_some() => {
            Receiver::Unknown
        }
        _ => Receiver::Unchecked,
    }
}

/// The type of the value `value` where it is written. A capitalized name
/// the file doesn't declare is a class, read as one elsewhere; a lowercase
/// one is a value whose type is not known here.
fn value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
        return Receiver::Unknown;
    }
    match value.kind() {
        "identifier" => {
            let name = text(value, source);
            match name {
                "this" => return Receiver::Unchecked,
                "super" => return parent_class(value, source),
                _ => {}
            }
            variable(value, name, source, depth).unwrap_or(
                if name.starts_with(char::is_uppercase) {
                    Receiver::Unchecked
                } else {
                    Receiver::Unknown
                },
            )
        }
        "field_access" => {
            let (Some(base), Some(field)) = (
                value.child_by_field_name("object"),
                value.child_by_field_name("field"),
            ) else {
                return Receiver::Unknown;
            };
            if base.kind() == "identifier" && text(base, source) == "this" {
                return field_of_class(value, text(field, source), source, depth)
                    .unwrap_or(Receiver::Unknown);
            }
            // `Outer.Inner.make()`: a class inside a class.
            match path(value, source) {
                Some(parts) if parts.iter().all(|p| p.starts_with(char::is_uppercase)) => {
                    Receiver::Typed(parts[parts.len() - 2..].join("::"))
                }
                _ => Receiver::Unknown,
            }
        }
        "object_creation_expression" => typed(value.child_by_field_name("type"), source, type_name),
        "method_invocation" => result(value),
        "cast_expression" | "parenthesized_type_cast" => {
            typed(value.child_by_field_name("type"), source, type_name)
        }
        "parenthesized_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// The class the class around `at` extends: what `super.run()` calls.
/// A class that extends none extends `Object`, outside the tree.
fn parent_class<'t>(at: Node<'t>, source: &Code<'t>) -> Receiver {
    let Some(class) = super::ancestor(at, source, &["class_declaration"]) else {
        return Receiver::Unknown;
    };
    let mut cursor = class.walk();
    let parent = class
        .named_children(&mut cursor)
        .find(|c| c.kind() == "superclass");
    typed(parent.and_then(|p| p.named_child(0)), source, type_name)
}

/// `a.b.C` as its names, when it is only names.
fn path<'t>(mut node: Node<'t>, source: &Code<'t>) -> Option<Vec<String>> {
    let mut parts = vec![];
    loop {
        match node.kind() {
            "identifier" => break,
            "field_access" => {
                parts.push(text(node.child_by_field_name("field")?, source).to_owned());
                node = node.child_by_field_name("object")?;
            }
            _ => return None,
        }
    }
    parts.push(text(node, source).to_owned());
    parts.reverse();
    Some(parts)
}

/// The type of `name` where `at` reads it: a local before it in the blocks
/// around it, a parameter of a closure, a loop, a `catch` or a method,
/// then a field of the class around.
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = source.parent(child) {
        match parent.kind() {
            "block" | "source_file" | "closure" => {
                let mut cursor = parent.walk();
                for stmt in parent.named_children(&mut cursor) {
                    if stmt.start_byte() >= child.start_byte() {
                        break;
                    }
                    if let Some(found) = declares(stmt, name, source, depth) {
                        return Some(found);
                    }
                    if stmt.kind() == "closure_parameters"
                        && let Some(found) = parameter(stmt, name, source)
                    {
                        return Some(found);
                    }
                }
            }
            "method_declaration" | "constructor_declaration" | "lambda_expression" => {
                let params = parent.child_by_field_name("parameters");
                if let Some(found) = params.and_then(|p| parameter(p, name, source)) {
                    return Some(found);
                }
            }
            "for_in_statement" => {
                if parent
                    .child_by_field_name("variable")
                    .is_some_and(|v| text(v, source) == name)
                {
                    return Some(typed(parent.child_by_field_name("type"), source, type_name));
                }
            }
            "for_statement" => {
                let init = parent.child_by_field_name("init");
                if let Some(found) = init.and_then(|i| declares(i, name, source, depth)) {
                    return Some(found);
                }
            }
            "catch_clause" => {
                let param = parent.child_by_field_name("parameter");
                if param
                    .and_then(|p| p.child_by_field_name("name"))
                    .is_some_and(|n| text(n, source) == name)
                {
                    return Some(typed(
                        param.and_then(|p| p.child_by_field_name("type")),
                        source,
                        type_name,
                    ));
                }
            }
            "class_body" => return field_of_class(child, name, source, depth),
            _ => {}
        }
        child = parent;
    }
    None
}

/// The type a parameter list gives `name`: `(Helper h)`, a closure's
/// `{ Helper h -> }`, or for an untyped one, no known type.
fn parameter<'t>(params: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
    if params.kind() == "identifier" {
        return (text(params, source) == name).then_some(Receiver::Unknown);
    }
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .find(|p| {
            p.child_by_field_name("name")
                .is_some_and(|n| text(n, source) == name)
        })
        .map(|p| typed(p.child_by_field_name("type"), source, type_name))
}

/// The type a field of the class around `at` is declared with.
fn field_of_class<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut body = at;
    while body.kind() != "class_body" {
        body = source.parent(body)?;
    }
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .find_map(|member| declares(member, name, source, depth))
}

/// The type a local or a field declaration gives `name`: the type written,
/// or for `def`, `var` or none, the type its value is made of.
fn declares<'t>(stmt: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    if !matches!(
        stmt.kind(),
        "local_variable_declaration" | "field_declaration"
    ) {
        return None;
    }
    let ty = stmt.child_by_field_name("type");
    let mut cursor = stmt.walk();
    let declarator = std::iter::once(stmt)
        .chain(
            stmt.named_children(&mut cursor)
                .filter(|c| c.kind() == "variable_declarator"),
        )
        .find(|d| {
            d.child_by_field_name("name")
                .is_some_and(|n| text(n, source) == name)
        })?;
    let ty = declarator.child_by_field_name("type").or(ty);
    if let Some(found) = ty.and_then(|t| type_name(t, source)) {
        return Some(Receiver::Typed(found));
    }
    let written = ty.is_some_and(|t| !matches!(text(t, source), "def" | "var"));
    if written {
        return Some(Receiver::Unknown);
    }
    Some(
        declarator
            .child_by_field_name("value")
            .map_or(Receiver::Unknown, |v| value(v, source, depth + 1)),
    )
}

/// `Foo` of `Foo`, `Foo<T>`; `Outer::Inner` of `a.b.Outer.Inner`; nothing
/// for `def`, `var`, a primitive or an array.
fn type_name<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    while ty.kind() == "generic_type" {
        ty = ty.child_by_field_name("base")?;
    }
    match ty.kind() {
        "type_identifier" => {
            let name = text(ty, source);
            name.starts_with(char::is_uppercase)
                .then(|| name.to_owned())
        }
        "qualified_type" => {
            let mut cursor = ty.walk();
            let names: Vec<&str> = ty
                .named_children(&mut cursor)
                .map(|n| text(n, source))
                .collect();
            let last = names.last()?;
            Some(match names.len() {
                1 => (*last).to_owned(),
                n if names[n - 2].starts_with(char::is_uppercase) => {
                    format!("{}::{last}", names[n - 2])
                }
                _ => (*last).to_owned(),
            })
        }
        _ => None,
    }
}

/// The type a method declares it returns.
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "method_declaration" {
        return None;
    }
    type_name(def.child_by_field_name("return_type")?, source)
}
