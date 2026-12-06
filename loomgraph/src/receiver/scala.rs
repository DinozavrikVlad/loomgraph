//! Scala: a value's type from its declaration (`val x: Foo`, a parameter,
//! a class parameter, a member of the class), from what builds it
//! (`new Foo()`, `Foo(…)`) or from what the method it comes from returns.

use tree_sitter::Node;

use super::{MAX_DEPTH, result};
use crate::extract::{Code, Receiver, text, typed};

/// What the call at `call` is made on: the value before `.`. A bare
/// `f(x)` where `f` is a parameter or a `val` calls a value, which no
/// definition fits.
pub(super) fn of<'t>(call: Node<'t>, source: &Code<'t>) -> Receiver {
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
        "instance_expression" => typed(type_of_new(value), source, type_name),
        "call_expression" => constructed(value, source).unwrap_or_else(|| result(value)),
        "parenthesized_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// The one type the class around `at` extends: what `super.run()` calls.
/// With traits mixed in, the method may come from any of them.
fn parent_class<'t>(at: Node<'t>, source: &Code<'t>) -> Receiver {
    let classes = ["class_definition", "object_definition", "trait_definition"];
    let Some(extend) =
        super::ancestor(at, source, &classes).and_then(|class| class.child_by_field_name("extend"))
    else {
        return Receiver::Unknown;
    };
    let mut cursor = extend.walk();
    let types: Vec<Node> = extend
        .children_by_field_name("type", &mut cursor)
        .filter(Node::is_named)
        .collect();
    match types.as_slice() {
        [one] => typed(Some(*one), source, type_name),
        _ => Receiver::Unknown,
    }
}

/// `a.b.C` as its names, when it is only names.
fn path<'t>(mut node: Node<'t>, source: &Code<'t>) -> Option<Vec<String>> {
    let mut parts = vec![];
    loop {
        match node.kind() {
            "identifier" => break,
            "field_expression" => {
                parts.push(text(node.child_by_field_name("field")?, source).to_owned());
                node = node.child_by_field_name("value")?;
            }
            _ => return None,
        }
    }
    parts.push(text(node, source).to_owned());
    parts.reverse();
    Some(parts)
}

/// `Point(1, 2)`: the companion's `apply`, by Scala's naming of types
/// with a capital letter, builds a `Point`.
fn constructed<'t>(call: Node<'t>, source: &Code<'t>) -> Option<Receiver> {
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
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = source.parent(child) {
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
fn bound<'t>(pattern: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
    let mut stack = vec![pattern];
    while let Some(n) = stack.pop() {
        if n.kind() == "typed_pattern"
            && n.child_by_field_name("pattern")
                .is_some_and(|p| p.kind() == "identifier" && text(p, source) == name)
        {
            return Some(typed(n.child_by_field_name("type"), source, type_name));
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
fn parameter<'t>(params: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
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
                return Some(typed(n.child_by_field_name("type"), source, type_name));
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
fn member<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut class = at;
    while !matches!(
        class.kind(),
        "class_definition" | "object_definition" | "trait_definition"
    ) {
        class = source.parent(class)?;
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
fn declares<'t>(stmt: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    if !matches!(stmt.kind(), "val_definition" | "var_definition") {
        return None;
    }
    let pattern = stmt.child_by_field_name("pattern")?;
    if pattern.kind() != "identifier" || text(pattern, source) != name {
        return None;
    }
    if let Some(ty) = stmt.child_by_field_name("type") {
        return Some(typed(Some(ty), source, type_name));
    }
    Some(
        stmt.child_by_field_name("value")
            .map_or(Receiver::Unknown, |v| value(v, source, depth + 1)),
    )
}

/// `Foo` of `Foo`, `Foo[T]`, `a.b.Foo`; nothing for a function, tuple or
/// compound type.
fn type_name<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    while ty.kind() == "generic_type" {
        ty = ty.child_by_field_name("type")?;
    }
    match ty.kind() {
        "type_identifier" => Some(text(ty, source).to_owned()),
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
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "function_definition" {
        return None;
    }
    if let Some(ty) = def.child_by_field_name("return_type") {
        return type_name(ty, source);
    }
    let body = def.child_by_field_name("body")?;
    let made = match body.kind() {
        "instance_expression" => typed(type_of_new(body), source, type_name),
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
pub(super) fn extends<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "function_definition" {
        return None;
    }
    let extension = super::ancestor(def, source, &["extension_definition"])?;
    let params = extension.child_by_field_name("parameters")?;
    let first = params.named_child(0)?;
    match typed(first.child_by_field_name("type"), source, type_name) {
        Receiver::Typed(ty) => Some(ty),
        _ => None,
    }
}
