//! Swift: a value's type from its declaration (`let x: Foo`, a parameter, a
//! property of the type around), its constructor call (`Foo()`) or what
//! the function it comes from returns. `[Foo]` is an `Array` and `[K: V]`
//! a `Dictionary`: only what an extension of those adds fits.

use tree_sitter::Node;

use super::{MAX_DEPTH, MAX_NESTING, result};
use crate::extract::{Code, Context, Init, Param, Receiver, text, typed};

/// What the call at `call` is made on: the value before `.`, or for
/// `.f(…)` the type its context expects.
pub(super) fn of<'t>(call: Node<'t>, source: &Code<'t>) -> Receiver {
    match call.named_child(0) {
        Some(c) if c.kind() == "navigation_expression" => c
            .child_by_field_name("target")
            .map_or(Receiver::Unchecked, |v| value(v, source, 0)),
        Some(c) if c.kind() == "prefix_expression" => expected(call, source)
            .map_or(Receiver::Unchecked, |context| {
                Receiver::Expected(Box::new(context))
            }),
        _ => Receiver::Unchecked,
    }
}

/// The type the place of the value `at` expects: an argument's parameter,
/// a declared property, what the function around returns, a parameter's
/// default, or one value of an array literal in one of those; nothing in
/// arrays nested deeper than `MAX_NESTING`.
fn expected<'t>(mut at: Node<'t>, source: &Code<'t>) -> Option<Context> {
    let mut arrays = 0;
    let mut parent = source.parent(at)?;
    while parent.kind() == "array_literal" {
        arrays += 1;
        if arrays > MAX_NESTING {
            return None;
        }
        at = parent;
        parent = source.parent(at)?;
    }
    let mut context = match parent.kind() {
        "value_argument" => {
            let label = parent
                .child_by_field_name("name")
                .map_or("_", |l| text(l, source));
            let call = source.parent(source.parent(source.parent(parent)?)?)?;
            (call.kind() == "call_expression")
                .then(|| Context::Argument(result(call), label.to_owned()))
        }
        // `@Option(name: .long)`: the label is the name before `:`.
        "attribute" => {
            let colon = source.prev_sibling(at).filter(|s| s.kind() == ":");
            let label = colon
                .and_then(|c| source.prev_sibling(c))
                .filter(|l| l.kind() == "simple_identifier")
                .map_or("_", |l| text(l, source));
            Some(Context::Argument(result(parent), label.to_owned()))
        }
        "property_declaration" | "parameter"
            if parent.child_by_field_name("value") == Some(at)
                || parent.child_by_field_name("default_value") == Some(at) =>
        {
            let ty = if parent.kind() == "parameter" {
                type_child(parent)
            } else {
                parent
                    .named_children(&mut parent.walk())
                    .find(|c| c.kind() == "type_annotation")
                    .and_then(type_child)
            };
            declared(ty?, source)
        }
        "control_transfer_statement" => returned(parent, source),
        // The one expression of a function's body is what it returns.
        "statements"
            if parent.named_child_count() == 1
                && source
                    .parent(parent)
                    .is_some_and(|b| b.kind() == "function_body") =>
        {
            returned(at, source)
        }
        _ => None,
    }?;
    for _ in 0..arrays {
        context = Context::Element(Box::new(context));
    }
    Some(context)
}

/// The type a type node declares, with the type of one value of an array.
fn declared<'t>(ty: Node<'t>, source: &Code<'t>) -> Option<Context> {
    let item = (ty.kind() == "array_type")
        .then(|| type_child(ty))
        .flatten()
        .and_then(|e| type_name(e, source));
    type_name(ty, source).map(|t| Context::Type(t, item))
}

/// The type the function around `at` declares it returns.
fn returned<'t>(at: Node<'t>, source: &Code<'t>) -> Option<Context> {
    let mut up = source.parent(at);
    while let Some(n) = up {
        match n.kind() {
            "function_declaration" => {
                let ty = n.child_by_field_name("return_type")?;
                if text(ty, source) == "Self" {
                    return None;
                }
                return declared(ty, source);
            }
            "lambda_literal" | "computed_property" | "init_declaration" => return None,
            _ => up = source.parent(n),
        }
    }
    None
}

/// Each initializer in the tree under `root`, with the type it builds:
/// the types around it, an extension naming its type.
pub(crate) fn inits<'t>(root: Node<'t>, source: &Code<'t>) -> Vec<Init> {
    let mut found = vec![];
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.kind() == "init_declaration"
            && let Some(params) = params(node, source)
        {
            let mut owners = vec![];
            let mut up = source.parent(node);
            while let Some(n) = up {
                if n.kind() == "class_declaration"
                    && let Some(name) = n.child_by_field_name("name")
                {
                    let name = match name.kind() {
                        "type_identifier" => Some(text(name, source).to_owned()),
                        _ => type_name(name, source),
                    };
                    owners.extend(name);
                }
                up = source.parent(n);
            }
            if !owners.is_empty() {
                owners.reverse();
                found.push(Init {
                    owner: owners.join("::"),
                    params,
                });
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
    }
    found
}

/// The type of the value `value` where it is written. A name this file
/// does not declare stays `Unchecked`: a property of a superclass or of an
/// extension elsewhere.
fn value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
        return Receiver::Unknown;
    }
    match value.kind() {
        "simple_identifier" => {
            variable(value, text(value, source), source, depth).unwrap_or(Receiver::Unchecked)
        }
        // `self.store`: a property of the type around.
        "navigation_expression" => {
            let field = value
                .child_by_field_name("suffix")
                .and_then(|s| s.child_by_field_name("suffix"))
                .filter(|f| f.kind() == "simple_identifier");
            match (value.child_by_field_name("target"), field) {
                (Some(own), Some(field)) if own.kind() == "self_expression" => {
                    property(value, text(field, source), source, depth)
                        .unwrap_or(Receiver::Unchecked)
                }
                _ => Receiver::Unchecked,
            }
        }
        "call_expression" => constructed(value, source).unwrap_or_else(|| result(value)),
        "constructor_expression" => value
            .child_by_field_name("constructed_type")
            .and_then(|t| type_name(t, source))
            .map_or(Receiver::Unknown, Receiver::Typed),
        // `try f()`, `await f()`, `x!`: the value inside.
        "try_expression" | "await_expression" | "postfix_expression" => {
            let mut cursor = value.walk();
            value
                .named_children(&mut cursor)
                .filter(|c| !matches!(c.kind(), "try_operator" | "bang"))
                .last()
                .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1))
        }
        "line_string_literal" | "multi_line_string_literal" | "raw_string_literal" => {
            Receiver::Typed("String".to_owned())
        }
        "integer_literal" | "hex_literal" | "bin_literal" | "oct_literal" => {
            Receiver::Typed("Int".to_owned())
        }
        "real_literal" => Receiver::Typed("Double".to_owned()),
        "boolean_literal" => Receiver::Typed("Bool".to_owned()),
        "nil_literal" => Receiver::Unknown,
        "array_literal" => Receiver::Typed("Array".to_owned()),
        "dictionary_literal" => Receiver::Typed("Dictionary".to_owned()),
        _ => Receiver::Unchecked,
    }
}

/// `Foo(…)` or `Foo.Bar(…)`: a constructor call, by Swift's naming of
/// types with a capital letter.
fn constructed<'t>(call: Node<'t>, source: &Code<'t>) -> Option<Receiver> {
    let callee = call.named_child(0)?;
    let parts = names(callee, source)?;
    if !parts.iter().all(|p| p.starts_with(char::is_uppercase)) {
        return None;
    }
    Some(Receiver::Typed(match parts.as_slice() {
        [one] => one.clone(),
        [.., outer, inner] => format!("{outer}::{inner}"),
        [] => return None,
    }))
}

/// `a.b.C` as its names, when it is only names.
fn names<'t>(mut node: Node<'t>, source: &Code<'t>) -> Option<Vec<String>> {
    let mut parts = vec![];
    loop {
        match node.kind() {
            "simple_identifier" => break,
            "navigation_expression" => {
                let last = node
                    .child_by_field_name("suffix")?
                    .child_by_field_name("suffix")
                    .filter(|l| l.kind() == "simple_identifier")?;
                parts.push(text(last, source).to_owned());
                node = node.child_by_field_name("target")?;
            }
            _ => return None,
        }
    }
    parts.push(text(node, source).to_owned());
    parts.reverse();
    Some(parts)
}

/// The name a type node names: `Foo` of `Foo<T>` or `Foo?`, `Outer::Inner`
/// of `Outer.Inner`, `Array` of `[Foo]`.
fn type_name<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    loop {
        ty = match ty.kind() {
            "optional_type" => ty.child_by_field_name("wrapped")?,
            // `P.Type`: a static method of `P` is called on it.
            "metatype" => ty.named_child(0)?,
            _ => break,
        };
    }
    match ty.kind() {
        "user_type" => {
            let mut cursor = ty.walk();
            let parts: Vec<&str> = ty
                .named_children(&mut cursor)
                .filter(|n| n.kind() == "type_identifier")
                .map(|n| text(n, source))
                .collect();
            match parts.as_slice() {
                [] => None,
                [one] => Some((*one).to_owned()),
                [.., outer, inner] => Some(format!("{outer}::{inner}")),
            }
        }
        "array_type" => Some("Array".to_owned()),
        "dictionary_type" => Some("Dictionary".to_owned()),
        _ => None,
    }
}

/// The type node among `node`'s children, as a parameter or a type
/// annotation holds it.
fn type_child(node: Node) -> Option<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|c| {
        matches!(
            c.kind(),
            "user_type" | "optional_type" | "array_type" | "dictionary_type" | "metatype"
        )
    })
}

/// The type of `name` where `at` reads it: a local `let` or `var` before
/// it in the blocks around it, a parameter of the function, then a
/// property of the type around or a global. A closure's or a loop's own
/// name, whose type is inferred, stays `Unchecked`.
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = source.parent(child) {
        match parent.kind() {
            "statements" => {
                let mut cursor = parent.walk();
                for stmt in parent.named_children(&mut cursor) {
                    if stmt.start_byte() >= child.start_byte() {
                        break;
                    }
                    if let Some(found) = declares(stmt, name, source, depth) {
                        return Some(found);
                    }
                }
            }
            "lambda_literal" | "for_statement" => {
                let mut cursor = parent.walk();
                let binds = parent.named_children(&mut cursor).any(|c| {
                    matches!(c.kind(), "lambda_function_type" | "pattern")
                        && text(c, source)
                            .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                            .any(|word| word == name)
                });
                if binds {
                    return Some(Receiver::Unchecked);
                }
            }
            "function_declaration" | "init_declaration" => {
                let mut cursor = parent.walk();
                for p in parent.named_children(&mut cursor) {
                    if p.kind() == "parameter"
                        && p.child_by_field_name("name").map(|n| text(n, source)) == Some(name)
                    {
                        return Some(typed(type_child(p), source, type_name));
                    }
                }
            }
            "class_body" | "enum_class_body" => return property(child, name, source, depth),
            "source_file" => {
                let mut cursor = parent.walk();
                return parent
                    .named_children(&mut cursor)
                    .find_map(|s| declares(s, name, source, depth));
            }
            _ => {}
        }
        child = parent;
    }
    None
}

/// The type a property of the type around `at` is declared with.
fn property<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut body = at;
    while !matches!(body.kind(), "class_body" | "enum_class_body") {
        body = source.parent(body)?;
    }
    let mut cursor = body.walk();
    body.named_children(&mut cursor)
        .find_map(|s| declares(s, name, source, depth))
}

/// The type `stmt` gives `name`, when it is a `let` or `var` of that name:
/// written, or that of its value.
fn declares<'t>(stmt: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    if stmt.kind() != "property_declaration" {
        return None;
    }
    let pattern = stmt.child_by_field_name("name")?;
    let bound = pattern
        .child_by_field_name("bound_identifier")
        .map_or_else(|| text(pattern, source), |b| text(b, source));
    if bound != name {
        return None;
    }
    let mut cursor = stmt.walk();
    if let Some(annotation) = stmt
        .named_children(&mut cursor)
        .find(|c| c.kind() == "type_annotation")
    {
        return Some(typed(type_child(annotation), source, type_name));
    }
    stmt.child_by_field_name("value")
        .map(|v| value(v, source, depth + 1))
}

/// A function's or an initializer's parameters, as a call names them.
pub(crate) fn params<'t>(def: Node<'t>, source: &Code<'t>) -> Option<Vec<Param>> {
    if !matches!(def.kind(), "function_declaration" | "init_declaration") {
        return None;
    }
    let mut cursor = def.walk();
    let children: Vec<Node> = def.children(&mut cursor).collect();
    let mut out = vec![];
    for (at, p) in children.iter().enumerate() {
        if p.kind() != "parameter" {
            continue;
        }
        let label = p
            .child_by_field_name("external_name")
            .or_else(|| p.child_by_field_name("name"))?;
        let closure = p
            .child_by_field_name("type")
            .is_some_and(|t| t.kind() == "function_type" || text(t, source).contains("->"));
        let mut inner = p.walk();
        let many = p.children(&mut inner).any(|n| n.kind() == "...");
        let ty = type_child(*p);
        let item = match ty {
            Some(t) if t.kind() == "array_type" => t
                .child_by_field_name("element")
                .or_else(|| t.named_child(0))
                .and_then(|e| type_name(e, source)),
            Some(t) if many => type_name(t, source),
            _ => None,
        };
        out.push(Param {
            label: text(label, source).to_owned(),
            optional: closure || children.get(at + 1).is_some_and(|n| n.kind() == "="),
            many,
            ty: ty.and_then(|t| type_name(t, source)),
            item,
        });
    }
    Some(out)
}

/// The argument labels of `call`, `_` for an argument without one. A
/// trailing closure has none and is not counted.
pub(crate) fn labels<'t>(call: Node<'t>, source: &Code<'t>) -> Option<Vec<String>> {
    if call.kind() != "call_expression" {
        return None;
    }
    let mut cursor = call.walk();
    let suffix = call
        .named_children(&mut cursor)
        .find(|c| c.kind() == "call_suffix")?;
    let mut inner = suffix.walk();
    let Some(arguments) = suffix
        .named_children(&mut inner)
        .find(|c| c.kind() == "value_arguments")
    else {
        return Some(vec![]);
    };
    let mut each = arguments.walk();
    Some(
        arguments
            .named_children(&mut each)
            .filter(|a| a.kind() == "value_argument")
            .map(|a| {
                a.child_by_field_name("name")
                    .map_or_else(|| "_".to_owned(), |l| text(l, source).to_owned())
            })
            .collect(),
    )
}

/// The type a function declares it returns. `Self` is returned as `self`:
/// the caller knows the type.
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    if def.kind() != "function_declaration" {
        return None;
    }
    let ty = def.child_by_field_name("return_type")?;
    match ty.kind() {
        "user_type" if text(ty, source) == "Self" => Some("self".to_owned()),
        _ => type_name(ty, source),
    }
}
