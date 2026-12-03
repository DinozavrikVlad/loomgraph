//! Dart: a value's type from its declaration (`Foo x`, a parameter, a
//! field of the class), its constructor call (`Foo()`, `Foo.named()`,
//! `const Foo()`) or what the function it comes from returns, past
//! `await`.

use tree_sitter::Node;

use super::result;
use crate::extract::Receiver;

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

/// What the call at `call` is made on: the value before `.` or `?.`.
pub(super) fn of(call: Node, source: &[u8]) -> Receiver {
    call.child_by_field_name("function")
        .filter(|f| {
            matches!(
                f.kind(),
                "member_expression" | "null_aware_member_expression"
            )
        })
        .and_then(|f| f.child_by_field_name("object"))
        .map_or(Receiver::Unchecked, |v| value(v, source, 0))
}

/// The type of the value `value` where it is written. A name this file
/// does not declare stays `Unchecked`: a field of a superclass, a
/// top-level variable of another file.
fn value(value: Node, source: &[u8], depth: u8) -> Receiver {
    if depth > 4 {
        return Receiver::Unknown;
    }
    match value.kind() {
        "identifier" => {
            variable(value, text(value, source), source, depth).unwrap_or(Receiver::Unchecked)
        }
        "this" | "super" => Receiver::Unchecked,
        "member_expression" => {
            let object = value.child_by_field_name("object");
            let property = value.child_by_field_name("property");
            match (object, property) {
                (Some(o), Some(p)) if o.kind() == "this" => {
                    field(value, text(p, source), source, depth).unwrap_or(Receiver::Unchecked)
                }
                _ => Receiver::Unchecked,
            }
        }
        "call_expression" => constructed(value, source).unwrap_or_else(|| result(value)),
        "new_expression" | "const_object_expression" => {
            typed(value.child_by_field_name("type"), source)
        }
        // `await f()` is read as a unary expression around the await.
        "unary_expression"
            if value
                .named_child(0)
                .is_some_and(|n| n.kind() == "await_expression") =>
        {
            value
                .named_child(0)
                .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1))
        }
        "await_expression" | "parenthesized_expression" | "null_assertion_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        kind if kind.ends_with("_literal") => Receiver::Unknown,
        _ => Receiver::Unchecked,
    }
}

/// `Foo(…)` or `Foo.named(…)`: a constructor, by Dart's naming of types
/// with a capital letter.
fn constructed(call: Node, source: &[u8]) -> Option<Receiver> {
    let function = call.child_by_field_name("function")?;
    let name = match function.kind() {
        "identifier" => function,
        "member_expression" => function
            .child_by_field_name("object")
            .filter(|o| o.kind() == "identifier")?,
        _ => return None,
    };
    let name = text(name, source);
    name.starts_with(char::is_uppercase)
        .then(|| Receiver::Typed(name.to_owned()))
}

/// The type of `name` where `at` reads it: a local before it in the blocks
/// around it, a parameter of a closure or of the function, a field of the
/// class, then a top-level variable.
fn variable(at: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = child.parent() {
        match parent.kind() {
            "block" => {
                let mut cursor = parent.walk();
                for stmt in parent.named_children(&mut cursor) {
                    if stmt.start_byte() >= child.start_byte() {
                        break;
                    }
                    if stmt.kind() == "local_variable_declaration"
                        && let Some(found) = local(stmt, name, source, depth)
                    {
                        return Some(found);
                    }
                }
            }
            "function_expression" | "function_declaration" | "method_declaration" => {
                if let Some(found) = parameter(parent, name, source) {
                    return Some(found);
                }
            }
            "class_body" => return field(child, name, source, depth),
            "source_file" => {
                let mut cursor = parent.walk();
                return parent
                    .named_children(&mut cursor)
                    .find_map(|n| declared(n, name, source, depth));
            }
            _ => {}
        }
        child = parent;
    }
    None
}

/// The type `var x = …`, `final x = …` or `Foo x = …` gives `name`.
fn local(stmt: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut cursor = stmt.walk();
    let decl = stmt
        .named_children(&mut cursor)
        .find(|n| n.kind() == "initialized_variable_declaration")?;
    let ty = type_child(decl);
    let mut found = None;
    if decl
        .child_by_field_name("name")
        .is_some_and(|n| text(n, source) == name)
    {
        found = Some(decl.child_by_field_name("value"));
    } else {
        let mut inner = decl.walk();
        for more in decl.named_children(&mut inner) {
            if more.kind() == "initialized_identifier"
                && more
                    .child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == name)
            {
                found = Some(more.child_by_field_name("value"));
            }
        }
    }
    let init = found?;
    Some(match (ty, init) {
        (Some(ty), _) => typed(Some(ty), source),
        (None, Some(v)) => value(v, source, depth + 1),
        (None, None) => Receiver::Unknown,
    })
}

/// The type a parameter of the function `def` is declared with.
fn parameter(def: Node, name: &str, source: &[u8]) -> Option<Receiver> {
    let list = match def.kind() {
        "function_expression" => def.child_by_field_name("parameters"),
        _ => signature(def).and_then(|s| s.child_by_field_name("parameters")),
    }?;
    let mut params = vec![];
    let mut cursor = list.walk();
    for p in list.named_children(&mut cursor) {
        if p.kind() == "optional_formal_parameters" {
            let mut inner = p.walk();
            params.extend(p.named_children(&mut inner));
        } else {
            params.push(p);
        }
    }
    let p = params.into_iter().find(|p| {
        p.kind() == "formal_parameter"
            && p.child_by_field_name("name")
                .is_some_and(|n| text(n, source) == name)
    })?;
    // `this.x` takes the field's type, declared elsewhere in the class.
    let mut cursor = p.walk();
    if p.named_children(&mut cursor)
        .any(|n| n.kind() == "field_formal_parameter")
    {
        return field(def, name, source, 0);
    }
    Some(typed(type_child(p), source))
}

/// The type a field of the class around `at` is declared with.
fn field(at: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut class = at;
    while !matches!(
        class.kind(),
        "class_declaration" | "mixin_declaration" | "extension_declaration" | "enum_declaration"
    ) {
        class = class.parent()?;
    }
    let body = class.child_by_field_name("body").or_else(|| {
        let mut cursor = class.walk();
        class
            .named_children(&mut cursor)
            .find(|n| n.kind().ends_with("body"))
    })?;
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .filter(|m| m.kind() == "member_declaration")
        .find_map(|m| {
            let mut inner = m.walk();
            m.named_children(&mut inner)
                .filter(|d| d.kind() == "declaration")
                .find_map(|d| declared(d, name, source, depth))
        })
}

/// The type a `declaration` (a field, a top-level variable) gives `name`.
fn declared(decl: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let ty = type_child(decl);
    let mut cursor = decl.walk();
    for part in decl.named_children(&mut cursor) {
        let list: Vec<Node> = match part.kind() {
            "initialized_identifier_list" | "static_final_declaration_list" => {
                let mut inner = part.walk();
                part.named_children(&mut inner).collect()
            }
            "top_level_variable_declaration" | "declaration" => {
                if let Some(found) = declared(part, name, source, depth) {
                    return Some(found);
                }
                continue;
            }
            _ => continue,
        };
        for one in list {
            if one
                .child_by_field_name("name")
                .is_some_and(|n| text(n, source) == name)
            {
                return Some(match (ty, one.child_by_field_name("value")) {
                    (Some(ty), _) => typed(Some(ty), source),
                    (None, Some(v)) => value(v, source, depth + 1),
                    (None, None) => Receiver::Unknown,
                });
            }
        }
    }
    None
}

fn type_child(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|n| n.kind() == "type")
}

fn typed(ty: Option<Node>, source: &[u8]) -> Receiver {
    ty.and_then(|t| type_name(t, source))
        .map_or(Receiver::Unknown, Receiver::Typed)
}

/// `Foo` of `Foo`, `Foo<T>`, `Foo?`, `p.Foo`; `T` of `Future<T>` and
/// `FutureOr<T>`, as `await` gives it; nothing for a function or record
/// type.
fn type_name(ty: Node, source: &[u8]) -> Option<String> {
    let mut cursor = ty.walk();
    let children: Vec<Node> = ty.named_children(&mut cursor).collect();
    let name = children
        .iter()
        .rev()
        .find(|n| n.kind() == "type_identifier")?;
    let name = text(*name, source);
    if matches!(name, "Future" | "FutureOr") {
        let args = children.iter().find(|n| n.kind() == "type_arguments")?;
        let mut inner = args.walk();
        let first = args
            .named_children(&mut inner)
            .find(|n| n.kind() == "type")?;
        return type_name(first, source);
    }
    Some(name.to_owned())
}

/// The signature of a function or method definition.
fn signature(def: Node) -> Option<Node> {
    let mut at = def;
    for _ in 0..3 {
        let mut cursor = at.walk();
        let next = at.named_children(&mut cursor).find(|n| {
            matches!(
                n.kind(),
                "function_signature" | "getter_signature" | "method_signature" | "declaration"
            )
        })?;
        if matches!(next.kind(), "function_signature" | "getter_signature") {
            return Some(next);
        }
        at = next;
    }
    None
}

/// The type a function, method or getter says it returns.
pub(super) fn returns(def: Node, source: &[u8]) -> Option<String> {
    let sig = if matches!(def.kind(), "function_signature" | "getter_signature") {
        def
    } else {
        signature(def)?
    };
    let ty = sig
        .child_by_field_name("return_type")
        .or_else(|| type_child(sig))?;
    type_name(ty, source)
}
