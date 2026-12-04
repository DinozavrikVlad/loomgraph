//! Scala: a value's type from its declaration (`val x: Foo`, a parameter,
//! a class parameter, a member of the class), from what builds it
//! (`new Foo()`, `Foo(…)`) or from what the method it comes from returns.

use tree_sitter::Node;

use super::result;
use crate::extract::Receiver;

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

/// What the call at `call` is made on: the value before `.`. A bare
/// `f(x)` where `f` is a parameter or a `val` calls a value, which no
/// definition fits.
pub(super) fn of(call: Node, source: &[u8]) -> Receiver {
    let Some(function) = call.child_by_field_name("function") else {
        return Receiver::Unchecked;
    };
    match function.kind() {
        "field_expression" => function
            .child_by_field_name("value")
            .map_or(Receiver::Unchecked, |v| value(v, source, 0)),
        "identifier" if variable(function, text(function, source), source, 0).is_some() => {
            Receiver::Unknown
        }
        _ => Receiver::Unchecked,
    }
}

/// The type of the value `value` where it is written. A capitalized name
/// this file doesn't declare is an object or a type, read as one
/// elsewhere; a lowercase one is a value whose type is not known here.
fn value(value: Node, source: &[u8], depth: u8) -> Receiver {
    if depth > 4 {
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
        "field_expression" => {
            let (Some(base), Some(field)) = (
                value.child_by_field_name("value"),
                value.child_by_field_name("field"),
            ) else {
                return Receiver::Unknown;
            };
            let name = text(field, source);
            if base.kind() == "identifier" && text(base, source) == "this" {
                return member(value, name, source, depth).unwrap_or(Receiver::Unknown);
            }
            // `Outer.Inner.run()`: an object inside an object.
            match path(value, source) {
                Some(parts) if parts.iter().all(|p| p.starts_with(char::is_uppercase)) => {
                    Receiver::Typed(parts[parts.len() - 2..].join("::"))
                }
                _ => Receiver::Unknown,
            }
        }
        "instance_expression" => typed(type_of_new(value), source),
        "call_expression" => constructed(value, source).unwrap_or_else(|| result(value)),
        "parenthesized_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// The one type the class around `at` extends: what `super.run()` calls.
/// With traits mixed in, the method may come from any of them.
fn parent_class(at: Node, source: &[u8]) -> Receiver {
    let classes = ["class_definition", "object_definition", "trait_definition"];
    let Some(extend) =
        super::ancestor(at, &classes).and_then(|class| class.child_by_field_name("extend"))
    else {
        return Receiver::Unknown;
    };
    let mut cursor = extend.walk();
    let types: Vec<Node> = extend
        .children_by_field_name("type", &mut cursor)
        .filter(Node::is_named)
        .collect();
    match types.as_slice() {
        [one] => typed(Some(*one), source),
        _ => Receiver::Unknown,
    }
}

/// `a.b.C` as its names, when it is only names.
fn path(node: Node, source: &[u8]) -> Option<Vec<String>> {
    match node.kind() {
        "identifier" => Some(vec![text(node, source).to_owned()]),
        "field_expression" => {
            let mut parts = path(node.child_by_field_name("value")?, source)?;
            parts.push(text(node.child_by_field_name("field")?, source).to_owned());
            Some(parts)
        }
        _ => None,
    }
}

/// `Point(1, 2)`: the companion's `apply`, by Scala's naming of types
/// with a capital letter, builds a `Point`.
fn constructed(call: Node, source: &[u8]) -> Option<Receiver> {
    let callee = call.child_by_field_name("function")?;
    let parts = path(callee, source)?;
    let last = parts.last()?;
    last.starts_with(char::is_uppercase)
        .then(|| Receiver::Typed(last.clone()))
}

/// The type `new` names: `Foo` of `new Foo(…)`, `new Foo[T](…)`.
fn type_of_new(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|n| {
        matches!(
            n.kind(),
            "type_identifier" | "generic_type" | "stable_type_identifier"
        )
    })
}

/// The type of `name` where `at` reads it: a `val` or `var` before it in
/// the blocks around it, a parameter of a closure, a case or a method,
/// then a member of the class around.
fn variable(at: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = child.parent() {
        match parent.kind() {
            "block" | "compilation_unit" | "template_body" => {
                let members = parent.kind() == "template_body";
                let mut cursor = parent.walk();
                for stmt in parent.named_children(&mut cursor) {
                    if !members && stmt.start_byte() >= child.start_byte() {
                        break;
                    }
                    if let Some(found) = declares(stmt, name, source, depth) {
                        return Some(found);
                    }
                }
            }
            "lambda_expression" => {
                if let Some(params) = parent.child_by_field_name("parameters")
                    && let Some(found) = parameter(params, name, source)
                {
                    return Some(found);
                }
            }
            "function_definition" | "extension_definition" => {
                let mut cursor = parent.walk();
                for params in parent
                    .named_children(&mut cursor)
                    .filter(|n| n.kind() == "parameters")
                {
                    if let Some(found) = parameter(params, name, source) {
                        return Some(found);
                    }
                }
            }
            // `case x: Foo =>`, `case Some(x) =>`, `for (x <- xs)`: a name
            // the pattern binds.
            "case_clause" | "for_expression" => {
                let binder = match parent.kind() {
                    "case_clause" => parent.child_by_field_name("pattern"),
                    _ => parent.child_by_field_name("enumerators"),
                };
                if let Some(binder) = binder
                    && let Some(found) = bound(binder, name, source)
                {
                    return Some(found);
                }
            }
            "class_definition" | "object_definition" | "trait_definition" => {
                return member(child, name, source, depth);
            }
            _ => {}
        }
        child = parent;
    }
    None
}

/// The type a pattern gives `name`, if it binds it: written in a typed
/// pattern, else not known.
fn bound(pattern: Node, name: &str, source: &[u8]) -> Option<Receiver> {
    let mut stack = vec![pattern];
    while let Some(n) = stack.pop() {
        if n.kind() == "typed_pattern"
            && n.child_by_field_name("pattern")
                .is_some_and(|p| p.kind() == "identifier" && text(p, source) == name)
        {
            return Some(typed(n.child_by_field_name("type"), source));
        }
        if n.kind() == "identifier" && text(n, source) == name {
            return Some(Receiver::Unknown);
        }
        // The value a generator reads from is not what it binds.
        if n.kind() == "enumerator" {
            if let Some(first) = n.named_child(0) {
                stack.push(first);
            }
            continue;
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    None
}

/// The type a parameter list gives `name`: `(x: Foo)`, or a closure's
/// `x =>`, whose type the compiler infers.
fn parameter(params: Node, name: &str, source: &[u8]) -> Option<Receiver> {
    if params.kind() == "identifier" {
        return (text(params, source) == name).then_some(Receiver::Unknown);
    }
    let mut stack = vec![params];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "parameter" | "binding" | "class_parameter"
                if n.child_by_field_name("name")
                    .is_some_and(|p| text(p, source) == name) =>
            {
                return Some(typed(n.child_by_field_name("type"), source));
            }
            "identifier" if text(n, source) == name => return Some(Receiver::Unknown),
            "parameters" | "bindings" | "class_parameters" => {
                let mut cursor = n.walk();
                stack.extend(n.named_children(&mut cursor));
            }
            _ => {}
        }
    }
    None
}

/// The type a member of the class around `at` is declared with: a class
/// parameter (`class A(store: Store)`) or a `val` or `var` of its body.
fn member(at: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut class = at;
    while !matches!(
        class.kind(),
        "class_definition" | "object_definition" | "trait_definition"
    ) {
        class = class.parent()?;
    }
    let mut cursor = class.walk();
    for params in class.children_by_field_name("class_parameters", &mut cursor) {
        if let Some(found) = parameter(params, name, source) {
            return Some(found);
        }
    }
    let body = class.child_by_field_name("body")?;
    let mut cursor = body.walk();
    for stmt in body.named_children(&mut cursor) {
        if let Some(found) = declares(stmt, name, source, depth) {
            return Some(found);
        }
    }
    None
}

/// The type `val name: T = …` or `val name = Foo()` gives `name`.
fn declares(stmt: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    if !matches!(stmt.kind(), "val_definition" | "var_definition") {
        return None;
    }
    let pattern = stmt.child_by_field_name("pattern")?;
    if pattern.kind() != "identifier" || text(pattern, source) != name {
        return None;
    }
    if let Some(ty) = stmt.child_by_field_name("type") {
        return Some(typed(Some(ty), source));
    }
    Some(
        stmt.child_by_field_name("value")
            .map_or(Receiver::Unknown, |v| value(v, source, depth + 1)),
    )
}

fn typed(ty: Option<Node>, source: &[u8]) -> Receiver {
    ty.and_then(|t| type_name(t, source))
        .map_or(Receiver::Unknown, Receiver::Typed)
}

/// `Foo` of `Foo`, `Foo[T]`, `a.b.Foo`; nothing for a function, tuple or
/// compound type.
fn type_name(ty: Node, source: &[u8]) -> Option<String> {
    match ty.kind() {
        "type_identifier" => Some(text(ty, source).to_owned()),
        "generic_type" => type_name(ty.child_by_field_name("type")?, source),
        "stable_type_identifier" => {
            let count = ty.named_child_count().checked_sub(1)?;
            let last = ty.named_child(u32::try_from(count).ok()?)?;
            Some(text(last, source).to_owned())
        }
        _ => None,
    }
}

/// The type a method declares it returns: written, or the class its body
/// builds (`def make() = new Foo()`, `def make() = Foo()`).
pub(super) fn returns(def: Node, source: &[u8]) -> Option<String> {
    if def.kind() != "function_definition" {
        return None;
    }
    if let Some(ty) = def.child_by_field_name("return_type") {
        return type_name(ty, source);
    }
    let body = def.child_by_field_name("body")?;
    let made = match body.kind() {
        "instance_expression" => typed(type_of_new(body), source),
        "call_expression" => constructed(body, source)?,
        _ => return None,
    };
    match made {
        Receiver::Typed(ty) => Some(ty),
        _ => None,
    }
}

/// The type an extension method extends: `String` of
/// `extension (s: String) def shout`.
pub(super) fn extends(def: Node, source: &[u8]) -> Option<String> {
    if def.kind() != "function_definition" {
        return None;
    }
    let extension = super::ancestor(def, &["extension_definition"])?;
    let params = extension.child_by_field_name("parameters")?;
    let first = params.named_child(0)?;
    match typed(first.child_by_field_name("type"), source) {
        Receiver::Typed(ty) => Some(ty),
        _ => None,
    }
}
