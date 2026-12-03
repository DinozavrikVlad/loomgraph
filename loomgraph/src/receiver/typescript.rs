//! TypeScript: a value's type from its annotation (`x: Foo`, `-> Foo`),
//! from `new Foo()` or `as Foo`, and of `this.x` from the class's field or
//! constructor parameter.

use tree_sitter::Node;

use super::{ancestor, result};
use crate::extract::Receiver;

const FUNCTIONS: [&str; 6] = [
    "function_declaration",
    "function_expression",
    "generator_function_declaration",
    "generator_function",
    "arrow_function",
    "method_definition",
];

const CLASSES: [&str; 3] = ["class_declaration", "abstract_class_declaration", "class"];

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

/// The type of the value `value` where it is written.
pub(super) fn value(value: Node, source: &[u8], depth: u8) -> Receiver {
    if depth > 4 {
        return Receiver::Unknown;
    }
    match value.kind() {
        "this" => Receiver::Unchecked,
        "super" => parent(value, source),
        "identifier" => variable(value, text(value, source), source, depth),
        "member_expression" => {
            let (Some(object), Some(property)) = (
                value.child_by_field_name("object"),
                value.child_by_field_name("property"),
            ) else {
                return Receiver::Unknown;
            };
            if object.kind() == "this" {
                return field(value, text(property, source), source, depth);
            }
            match self::value(object, source, depth + 1) {
                // `ns.store.save()`: a module's value, read as one elsewhere.
                Receiver::Unchecked => Receiver::Unchecked,
                _ => Receiver::Unknown,
            }
        }
        "new_expression" => match value.child_by_field_name("constructor") {
            Some(c) if c.kind() == "identifier" => Receiver::Typed(text(c, source).to_owned()),
            Some(c) if c.kind() == "member_expression" => c
                .child_by_field_name("property")
                .map_or(Receiver::Unknown, |p| {
                    Receiver::Typed(text(p, source).to_owned())
                }),
            _ => Receiver::Unknown,
        },
        "call_expression" => result(value),
        "as_expression" => {
            let count = value.named_child_count();
            let ty = count
                .checked_sub(1)
                .and_then(|i| u32::try_from(i).ok())
                .and_then(|i| value.named_child(i));
            typed(ty, source)
        }
        "await_expression"
        | "parenthesized_expression"
        | "non_null_expression"
        | "satisfies_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// `super` in a method: the class its class extends.
fn parent(at: Node, source: &[u8]) -> Receiver {
    let Some(class) = ancestor(at, &CLASSES) else {
        return Receiver::Unknown;
    };
    let mut cursor = class.walk();
    let heritage = class
        .named_children(&mut cursor)
        .find(|c| c.kind() == "class_heritage");
    let base = heritage.and_then(|h| {
        let mut inner = h.walk();
        h.named_children(&mut inner)
            .find(|c| c.kind() == "extends_clause")
            .and_then(|e| e.child_by_field_name("value"))
    });
    match base {
        Some(b) if b.kind() == "identifier" => Receiver::Typed(text(b, source).to_owned()),
        _ => Receiver::Unknown,
    }
}

/// The type of `name` where `at` reads it: a declaration in the blocks
/// around it or a parameter of the functions around it. A name nothing
/// declares is an import or a global, read as one elsewhere.
fn variable(at: Node, name: &str, source: &[u8], depth: u8) -> Receiver {
    let mut child = at;
    let mut scope = at.parent();
    while let Some(s) = scope {
        match s.kind() {
            "statement_block" | "program" | "switch_case" | "class_static_block" => {
                let mut cursor = s.walk();
                let found = s
                    .named_children(&mut cursor)
                    .find_map(|c| declares(c, name, source, depth));
                if let Some(found) = found {
                    return found;
                }
                if s.kind() == "program" {
                    return Receiver::Unchecked;
                }
            }
            "for_in_statement" | "for_statement" => {
                let left = s
                    .child_by_field_name("left")
                    .or_else(|| s.child_by_field_name("initializer"));
                if left.is_some_and(|l| l != child && mentions(l, name, source)) {
                    return Receiver::Unknown;
                }
            }
            "catch_clause" => {
                if s.child_by_field_name("parameter")
                    .is_some_and(|p| mentions(p, name, source))
                {
                    return Receiver::Unknown;
                }
            }
            kind if FUNCTIONS.contains(&kind) => {
                if let Some(found) = parameter(s, name, source) {
                    return found;
                }
            }
            _ => {}
        }
        child = s;
        scope = s.parent();
    }
    Receiver::Unchecked
}

/// The type a parameter of `function` named `name` is annotated with.
fn parameter(function: Node, name: &str, source: &[u8]) -> Option<Receiver> {
    // `x => x.run()`: one parameter, without parentheses or a type.
    if let Some(p) = function.child_by_field_name("parameter") {
        return mentions(p, name, source).then_some(Receiver::Unknown);
    }
    let params = function.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        let Some(pattern) = p.child_by_field_name("pattern") else {
            continue;
        };
        if pattern.kind() == "identifier" && text(pattern, source) == name {
            return Some(typed(p.child_by_field_name("type"), source));
        }
        if mentions(pattern, name, source) {
            return Some(Receiver::Unknown);
        }
    }
    None
}

/// The type statement `node` gives `name`, if it declares it: a variable,
/// written type first; a class is read as a name elsewhere, a function or
/// a name taken apart from an object has no type here.
fn declares(node: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let node = if node.kind() == "export_statement" {
        node.child_by_field_name("declaration")?
    } else {
        node
    };
    let named = |n: Node| {
        n.child_by_field_name("name")
            .is_some_and(|m| text(m, source) == name)
    };
    match node.kind() {
        "lexical_declaration" | "variable_declaration" => {
            let mut cursor = node.walk();
            for d in node.named_children(&mut cursor) {
                let Some(target) = d.child_by_field_name("name") else {
                    continue;
                };
                if target.kind() == "identifier" && text(target, source) == name {
                    if let Some(ty) = d.child_by_field_name("type") {
                        return Some(typed(Some(ty), source));
                    }
                    return Some(
                        d.child_by_field_name("value")
                            .map_or(Receiver::Unknown, |v| value(v, source, depth + 1)),
                    );
                }
                if mentions(target, name, source) {
                    return Some(Receiver::Unknown);
                }
            }
            None
        }
        kind if CLASSES.contains(&kind) && named(node) => Some(Receiver::Unchecked),
        "function_declaration" | "generator_function_declaration" if named(node) => {
            Some(Receiver::Unknown)
        }
        "import_statement" if mentions(node, name, source) => Some(Receiver::Unchecked),
        _ => None,
    }
}

fn mentions(node: Node, name: &str, source: &[u8]) -> bool {
    if matches!(
        node.kind(),
        "identifier" | "shorthand_property_identifier_pattern"
    ) {
        return text(node, source) == name;
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .any(|c| mentions(c, name, source))
}

/// The type of `this.name` in the class around `at`: its field, or a
/// constructor parameter that declares it (`private repo: Repo`).
fn field(at: Node, name: &str, source: &[u8], depth: u8) -> Receiver {
    let Some(body) = ancestor(at, &CLASSES).and_then(|c| c.child_by_field_name("body")) else {
        return Receiver::Unknown;
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "public_field_definition"
                if member
                    .child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == name) =>
            {
                if let Some(ty) = member.child_by_field_name("type") {
                    return typed(Some(ty), source);
                }
                return member
                    .child_by_field_name("value")
                    .map_or(Receiver::Unknown, |v| value(v, source, depth + 1));
            }
            "method_definition"
                if member
                    .child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == "constructor") =>
            {
                let Some(params) = member.child_by_field_name("parameters") else {
                    continue;
                };
                let mut inner = params.walk();
                for p in params.named_children(&mut inner) {
                    let mut modifiers = p.walk();
                    let property = p.named_children(&mut modifiers).any(|m| {
                        m.kind() == "accessibility_modifier"
                            || m.kind() == "override_modifier"
                            || text(m, source) == "readonly"
                    });
                    if property
                        && p.child_by_field_name("pattern")
                            .is_some_and(|n| text(n, source) == name)
                    {
                        return typed(p.child_by_field_name("type"), source);
                    }
                }
            }
            _ => {}
        }
    }
    Receiver::Unknown
}

fn typed(ty: Option<Node>, source: &[u8]) -> Receiver {
    ty.and_then(|t| type_name(t, source))
        .map_or(Receiver::Unknown, Receiver::Typed)
}

/// The class or interface a type names: `Foo` of `Foo`, `ns.Foo`,
/// `Foo<T>`, `Foo | undefined`, `Promise<Foo>`; `self` for `this`. `None`
/// for a built-in type, a literal, an array or a union of types.
fn type_name(ty: Node, source: &[u8]) -> Option<String> {
    match ty.kind() {
        "type_annotation" | "parenthesized_type" => type_name(ty.named_child(0)?, source),
        "type_identifier" => Some(text(ty, source).to_owned()),
        "nested_type_identifier" => type_name(ty.child_by_field_name("name")?, source),
        "this_type" => Some("self".to_owned()),
        "generic_type" => {
            let name = type_name(ty.child_by_field_name("name")?, source)?;
            if name == "Promise" {
                let args = ty.child_by_field_name("type_arguments")?;
                return type_name(args.named_child(0)?, source);
            }
            Some(name)
        }
        "union_type" => {
            let mut members = vec![];
            let mut stack = vec![ty];
            while let Some(m) = stack.pop() {
                if m.kind() == "union_type" {
                    let mut cursor = m.walk();
                    stack.extend(m.named_children(&mut cursor));
                } else if !matches!(
                    (m.kind(), text(m, source)),
                    ("literal_type" | "predefined_type", "undefined") | ("literal_type", "null")
                ) {
                    members.push(m);
                }
            }
            let [one] = members[..] else { return None };
            type_name(one, source)
        }
        _ => None,
    }
}

/// What a function or method says it returns; of a variable, what the
/// function it holds says.
pub(super) fn returns(def: Node, source: &[u8]) -> Option<String> {
    let def = if def.kind() == "variable_declarator" {
        def.child_by_field_name("value")?
    } else {
        def
    };
    type_name(def.child_by_field_name("return_type")?, source)
}
