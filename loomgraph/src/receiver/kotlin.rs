//! Kotlin: a value's type from its declaration (`val x: Foo`, a parameter,
//! a property of the class), its constructor call (`Foo()`) or what the
//! function it comes from returns; and the receiver of a closure written
//! for a parameter typed `Foo.() -> Unit`, where a bare `bar()` may be
//! `Foo`'s method.

use tree_sitter::Node;

use super::{MAX_DEPTH, result};
use crate::extract::{Code, Receiver, text, typed};

/// What the call at `call` is made on: the value before `.`, or for a bare
/// name the closures around it.
pub(super) fn of<'t>(call: Node<'t>, source: &Code<'t>) -> Receiver {
    match call.named_child(0) {
        Some(c) if c.kind() == "identifier" => {
            enclosing_block(call, source).unwrap_or(Receiver::Unchecked)
        }
        Some(c) if c.kind() == "navigation_expression" => c
            .named_child(0)
            .map_or(Receiver::Unchecked, |v| value(v, source, 0)),
        _ => Receiver::Unchecked,
    }
}

/// The type of the value `value` where it is written. A name this file
/// does not declare stays `Unchecked`: a property of a superclass or of a
/// closure's receiver, declared elsewhere.
pub(super) fn value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
        return Receiver::Unknown;
    }
    match value.kind() {
        "identifier" => {
            let name = text(value, source);
            variable(value, name, source, depth).unwrap_or(Receiver::Unchecked)
        }
        // `this.store`: a property of the class around.
        "navigation_expression" => {
            let (Some(base), Some(field)) = (value.named_child(0), value.named_child(1)) else {
                return Receiver::Unknown;
            };
            if base.kind() == "this_expression" && field.kind() == "identifier" {
                class_property(value, text(field, source), source, depth)
                    .unwrap_or(Receiver::Unchecked)
            } else {
                Receiver::Unchecked
            }
        }
        "call_expression" => scoped(value, source, depth)
            .or_else(|| constructed(value, source))
            .unwrap_or_else(|| result(value)),
        "parenthesized_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        "string_literal"
        | "number_literal"
        | "boolean_literal"
        | "character_literal"
        | "multiline_string_literal"
        | "collection_literal" => Receiver::Unknown,
        _ => Receiver::Unchecked,
    }
}

/// `x.apply { … }` and `x.also(f)`: the standard library gives `x` back.
/// Only the shape of those is taken, one closure or one argument, so a
/// method of the tree named `apply` with other arguments is left alone.
fn scoped<'t>(call: Node<'t>, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut cursor = call.walk();
    let parts: Vec<Node> = call.named_children(&mut cursor).collect();
    let [callee, arguments] = parts.as_slice() else {
        return None;
    };
    let one = match arguments.kind() {
        "annotated_lambda" => true,
        "value_arguments" => arguments.named_child_count() == 1,
        _ => false,
    };
    let name = callee.named_child(1)?;
    (one && callee.kind() == "navigation_expression"
        && matches!(text(name, source), "apply" | "also"))
    .then(|| callee.named_child(0).map(|x| value(x, source, depth + 1)))
    .flatten()
}

/// `Foo(…)` or `Foo.Bar(…)`: a constructor call, by Kotlin's naming of
/// types with a capital letter.
fn constructed<'t>(call: Node<'t>, source: &Code<'t>) -> Option<Receiver> {
    let callee = call.named_child(0)?;
    let name = match callee.kind() {
        "identifier" => text(callee, source).to_owned(),
        "navigation_expression" => {
            let parts = qualified_parts(callee, source)?;
            if !parts.iter().all(|p| p.starts_with(char::is_uppercase)) {
                return None;
            }
            parts.join("::")
        }
        _ => return None,
    };
    name.rsplit("::")
        .next()
        .is_some_and(|n| n.starts_with(char::is_uppercase))
        .then_some(Receiver::Typed(name))
}

/// `a.b.C` as its names, when it is only names.
fn qualified_parts<'t>(mut node: Node<'t>, source: &Code<'t>) -> Option<Vec<String>> {
    let mut parts = vec![];
    loop {
        match node.kind() {
            "identifier" => break,
            "navigation_expression" => {
                let last = node.named_child(1).filter(|l| l.kind() == "identifier")?;
                parts.push(text(last, source).to_owned());
                node = node.named_child(0)?;
            }
            _ => return None,
        }
    }
    parts.push(text(node, source).to_owned());
    parts.reverse();
    Some(parts)
}

/// The type of `name` where `at` reads it: a local `val` or `var` before it
/// in the blocks around it, a parameter of a closure or of the function,
/// then a property of the class around.
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = source.parent(child) {
        match parent.kind() {
            "statements" | "block" | "class_body" => {
                let mut cursor = parent.walk();
                for stmt in parent.named_children(&mut cursor) {
                    if stmt.start_byte() >= child.start_byte() && parent.kind() != "class_body" {
                        break;
                    }
                    if stmt.kind() == "property_declaration"
                        && let Some(found) = declares(stmt, name, source, depth)
                    {
                        return Some(found);
                    }
                }
            }
            "lambda_literal" => {
                let mut cursor = parent.walk();
                if let Some(params) = parent
                    .named_children(&mut cursor)
                    .find(|n| n.kind() == "lambda_parameters")
                {
                    let mut inner = params.walk();
                    for p in params.named_children(&mut inner) {
                        if p.kind() == "variable_declaration"
                            && declared_name(p, source) == Some(name)
                        {
                            return Some(typed(type_child(p), source, type_name));
                        }
                    }
                }
            }
            "function_declaration" => {
                let mut cursor = parent.walk();
                if let Some(params) = parent
                    .named_children(&mut cursor)
                    .find(|n| n.kind() == "function_value_parameters")
                {
                    let mut inner = params.walk();
                    for p in params.named_children(&mut inner) {
                        if p.kind() == "parameter" && declared_name(p, source) == Some(name) {
                            return Some(typed(type_child(p), source, type_name));
                        }
                    }
                }
            }
            "class_declaration" | "object_declaration" => {
                return class_property(child, name, source, depth);
            }
            "source_file" => {
                let mut cursor = parent.walk();
                return parent
                    .named_children(&mut cursor)
                    .filter(|s| s.kind() == "property_declaration")
                    .find_map(|s| declares(s, name, source, depth));
            }
            _ => {}
        }
        child = parent;
    }
    None
}

/// The type a property of the class around `at` is declared with: in its
/// primary constructor (`class A(val b: B)`) or its body.
fn class_property<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut class = at;
    while !matches!(class.kind(), "class_declaration" | "object_declaration") {
        class = source.parent(class)?;
    }
    let mut cursor = class.walk();
    for part in class.named_children(&mut cursor) {
        match part.kind() {
            "primary_constructor" => {
                let mut inner = part.walk();
                let params = part
                    .named_children(&mut inner)
                    .find(|n| n.kind() == "class_parameters");
                if let Some(params) = params {
                    let mut each = params.walk();
                    for p in params.named_children(&mut each) {
                        if p.kind() == "class_parameter" && declared_name(p, source) == Some(name) {
                            return Some(typed(type_child(p), source, type_name));
                        }
                    }
                }
            }
            "class_body" => {
                let mut inner = part.walk();
                for member in part.named_children(&mut inner) {
                    let member = if member.kind() == "class_member_declaration" {
                        member.named_child(0).unwrap_or(member)
                    } else {
                        member
                    };
                    if member.kind() == "property_declaration"
                        && let Some(found) = declares(member, name, source, depth)
                    {
                        return Some(found);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The type `val name: T = …` or `val name = Foo()` gives `name`.
fn declares<'t>(property: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut cursor = property.walk();
    let children: Vec<Node> = property.named_children(&mut cursor).collect();
    let var = children
        .iter()
        .find(|n| n.kind() == "variable_declaration")?;
    if declared_name(*var, source) != Some(name) {
        return None;
    }
    if let Some(ty) = type_child(*var) {
        return Some(typed(Some(ty), source, type_name));
    }
    // Delegated (`by lazy { … }`) or with a getter: no value to read here.
    if children
        .iter()
        .any(|n| matches!(n.kind(), "property_delegate" | "getter"))
    {
        return Some(Receiver::Unchecked);
    }
    let init = children
        .iter()
        .rev()
        .find(|n| n.start_byte() > var.end_byte())?;
    Some(value(*init, source, depth + 1))
}

fn declared_name<'t, 's>(node: Node<'t>, source: &'s Code<'t>) -> Option<&'s str> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|n| n.kind() == "identifier")
        .map(|n| text(n, source))
}

/// The type written in a declaration: the named child after its name.
fn type_child(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|n| {
        matches!(
            n.kind(),
            "user_type" | "nullable_type" | "parenthesized_type" | "function_type"
        )
    })
}

/// `Foo` of `Foo`, `Foo<T>`, `Foo?`, `a.b.Foo`; nothing for a function
/// type.
fn type_name<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    while matches!(ty.kind(), "nullable_type" | "parenthesized_type") {
        ty = ty.named_child(0)?;
    }
    match ty.kind() {
        "user_type" => {
            let mut cursor = ty.walk();
            let names: Vec<&str> = ty
                .named_children(&mut cursor)
                .filter(|n| n.kind() == "identifier")
                .map(|n| text(n, source))
                .collect();
            let last = names.last()?;
            Some(match names.len() {
                1 => (*last).to_owned(),
                _ => format!("{}::{last}", names[names.len() - 2]),
            })
        }
        _ => None,
    }
}

/// The type a function declares it returns: written, or the class an
/// expression body constructs (`fun f() = Foo()`).
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "function_declaration" {
        return None;
    }
    let mut cursor = def.walk();
    let children: Vec<Node> = def.named_children(&mut cursor).collect();
    let params = children
        .iter()
        .position(|n| n.kind() == "function_value_parameters")?;
    for n in &children[params + 1..] {
        match n.kind() {
            "user_type" | "nullable_type" | "parenthesized_type" => return type_name(*n, source),
            "function_body" => {
                let body = n.named_child(0)?;
                return match constructed(body, source)? {
                    Receiver::Typed(ty) => Some(ty),
                    _ => None,
                };
            }
            _ => {}
        }
    }
    None
}

/// The type an extension function extends: `Foo` of `fun Foo.bar()`.
pub(super) fn extends<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "function_declaration" {
        return None;
    }
    let name = def.child_by_field_name("name")?;
    let mut cursor = def.walk();
    let found = def
        .named_children(&mut cursor)
        .take_while(|n| n.start_byte() < name.start_byte())
        .find(|n| {
            matches!(
                n.kind(),
                "user_type" | "nullable_type" | "parenthesized_type"
            )
        })?;
    let ty = type_name(found, source)?;
    Some(ty.rsplit("::").next().unwrap_or(&ty).to_owned())
}

/// The receiver of the closure a function takes last: `Foo` of
/// `fun f(body: Foo.() -> Unit)`.
#[must_use]
pub fn block<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "function_declaration" {
        return None;
    }
    let mut cursor = def.walk();
    let params = def
        .named_children(&mut cursor)
        .find(|n| n.kind() == "function_value_parameters")?;
    let mut inner = params.walk();
    let last = params
        .named_children(&mut inner)
        .filter(|p| p.kind() == "parameter")
        .last()?;
    let function = type_child(last)?;
    let function = if function.kind() == "function_type" {
        function
    } else {
        // `(Foo.() -> Unit)?`
        let mut at = function;
        while at.kind() != "function_type" {
            at = at.named_child(0)?;
        }
        at
    };
    let mut each = function.walk();
    let receiver = function
        .named_children(&mut each)
        .take_while(|n| n.kind() != "function_type_parameters")
        .find(|n| {
            matches!(
                n.kind(),
                "user_type" | "nullable_type" | "parenthesized_type"
            )
        })?;
    type_name(receiver, source)
}

/// A bare call inside a closure passed to another call, `table { row() }`:
/// the call it is passed to, whose closure's receiver may own `row`.
fn enclosing_block<'t>(call: Node<'t>, source: &Code<'t>) -> Option<Receiver> {
    let mut at = source.parent(call)?;
    loop {
        match at.kind() {
            "lambda_literal" => {
                let annotated = source.parent(at)?;
                let owner = source.parent(annotated)?;
                if annotated.kind() == "annotated_lambda" && owner.kind() == "call_expression" {
                    // `table(1) { … }` parses as the call `table(1)` given a
                    // closure: the function is the inner call's.
                    let taker = owner
                        .named_child(0)
                        .filter(|c| c.kind() == "call_expression")
                        .unwrap_or(owner);
                    return Some(Receiver::Block(Box::new(result(taker))));
                }
                return None;
            }
            "function_declaration" | "class_declaration" | "object_declaration" | "source_file" => {
                return None;
            }
            _ => at = source.parent(at)?,
        }
    }
}
