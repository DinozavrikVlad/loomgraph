//! Zig: a value's type from its declaration (`var r: Runner`, a parameter,
//! `self: *Self`), its literal (`Runner{}`) or what the function it comes
//! from returns. A name a container declares (`util`, `Helper`) is a
//! namespace, read as one elsewhere; a name a payload binds (`|x|`) is of
//! no known type.

use tree_sitter::Node;

use super::result;
use crate::extract::{Field, Receiver};

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

/// What the call at `call` is made on. A bare `f(x)` where `f` is a local
/// or a parameter calls a function pointer, which no definition fits.
pub(super) fn of(call: Node, source: &[u8]) -> Receiver {
    let Some(function) = call.child_by_field_name("function") else {
        return Receiver::Unchecked;
    };
    match function.kind() {
        "identifier" => match variable(function, text(function, source), source, 0) {
            Some(_) => Receiver::Unknown,
            None => Receiver::Unchecked,
        },
        "field_expression" => function
            .child_by_field_name("object")
            .map_or(Receiver::Unknown, |o| object(o, source)),
        _ => Receiver::Unknown,
    }
}

/// The receiver a call's object gives: a namespace (`util.trim()`,
/// `Helper.init()`) is checked by name, a value by its type, and so is a
/// type in a namespace (`schema.Index.init()`). A namespace inside another
/// (`std.debug.print()`) is not followed.
fn object(node: Node, source: &[u8]) -> Receiver {
    match node.kind() {
        "field_expression" => match value(node, source, 0) {
            Receiver::Unchecked => node
                .child_by_field_name("member")
                .map(|m| text(m, source))
                .filter(|m| m.starts_with(char::is_uppercase))
                .map_or(Receiver::Unknown, |m| Receiver::Typed(m.to_owned())),
            found => found,
        },
        _ => value(node, source, 0),
    }
}

/// The type of the value `value` where it is written.
fn value(value: Node, source: &[u8], depth: u8) -> Receiver {
    if depth > 4 {
        return Receiver::Unknown;
    }
    match value.kind() {
        "identifier" => named(value, text(value, source), source, depth),
        "field_expression" => {
            let (Some(base), Some(member)) = (
                value.child_by_field_name("object"),
                value.child_by_field_name("member"),
            ) else {
                return Receiver::Unknown;
            };
            match self::value(base, source, depth + 1) {
                base @ (Receiver::Typed(_)
                | Receiver::Field(..)
                | Receiver::Result(_)
                | Receiver::Pending(..)) => {
                    Receiver::Field(Box::new(base), text(member, source).to_owned())
                }
                // `std.mem.Allocator`: a type in a namespace; `Gpa.init`, a
                // value of it whose type is not written here.
                Receiver::Unchecked if text(member, source).starts_with(char::is_uppercase) => {
                    Receiver::Unchecked
                }
                _ => Receiver::Unknown,
            }
        }
        "call_expression" => result(value),
        "struct_initializer" => typed(value.named_child(0), source),
        "try_expression" | "parenthesized_expression" | "address_of_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// What the name `name` read at `at` is: a local's or a parameter's
/// type; for a name a container declares, a namespace (an import, a type,
/// an alias of one) or its value's type. A name declared nowhere here is a
/// type when capitalized, else a value of no known type.
fn named(at: Node, name: &str, source: &[u8], depth: u8) -> Receiver {
    if let Some(found) = variable(at, name, source, depth) {
        return found;
    }
    if let Some(found) = member(at, name, source, depth) {
        return found;
    }
    if name.starts_with(char::is_uppercase) {
        Receiver::Unchecked
    } else {
        Receiver::Unknown
    }
}

/// What a container around `at`, or the file, declares `name` to be.
fn member(at: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut node = at;
    while let Some(parent) = node.parent() {
        if matches!(
            parent.kind(),
            "struct_declaration"
                | "union_declaration"
                | "enum_declaration"
                | "opaque_declaration"
                | "source_file"
        ) {
            let mut cursor = parent.walk();
            for decl in parent.named_children(&mut cursor) {
                let declared = match decl.kind() {
                    "variable_declaration" => decl.named_child(0),
                    "function_declaration" => decl.child_by_field_name("name"),
                    _ => None,
                };
                if declared.is_none_or(|d| text(d, source) != name) {
                    continue;
                }
                if decl.kind() == "function_declaration" || namespace(decl, source, depth) {
                    return Some(Receiver::Unchecked);
                }
                return declares(decl, name, source, depth);
            }
        }
        node = parent;
    }
    None
}

/// Whether the container-level `const` `decl` names a namespace: an
/// import, a type, `@This()`, or a path into one (`std.mem`,
/// `std.mem.Allocator`).
fn namespace(decl: Node, source: &[u8], depth: u8) -> bool {
    let name = decl.named_child(0).map_or("", |n| text(n, source));
    if name.starts_with(char::is_uppercase) {
        return true;
    }
    if decl.child_by_field_name("type").is_some() {
        return false;
    }
    decl.named_child(1)
        .is_some_and(|value| path_to_namespace(value, source, depth))
}

fn path_to_namespace(value: Node, source: &[u8], depth: u8) -> bool {
    if depth > 4 {
        return false;
    }
    match value.kind() {
        "builtin_function" | "struct_declaration" | "union_declaration" | "enum_declaration"
        | "opaque_declaration" => true,
        "field_expression" => {
            let member = value.child_by_field_name("member");
            if member.is_some_and(|m| text(m, source).starts_with(char::is_uppercase)) {
                return true;
            }
            value
                .child_by_field_name("object")
                .is_some_and(|o| path_to_namespace(o, source, depth + 1))
        }
        "identifier" => {
            let name = text(value, source);
            name.starts_with(char::is_uppercase)
                || matches!(
                    member(value, name, source, depth + 1),
                    Some(Receiver::Unchecked)
                )
        }
        _ => false,
    }
}

/// The type of `name` where `at` reads it: a `const` or `var` before it in
/// the blocks around it, a parameter, a payload. `None` for a name only a
/// container declares, or nothing.
fn variable(at: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    let mut child = at;
    while let Some(parent) = child.parent() {
        match parent.kind() {
            "block" => {
                let mut cursor = parent.walk();
                let before: Vec<Node> = parent
                    .named_children(&mut cursor)
                    .take_while(|s| s.end_byte() <= at.start_byte())
                    .collect();
                if let Some(found) = before
                    .iter()
                    .rev()
                    .find_map(|s| declares(*s, name, source, depth))
                {
                    return Some(found);
                }
            }
            "function_declaration" => {
                let params = parent
                    .named_children(&mut parent.walk())
                    .find(|c| c.kind() == "parameters");
                let found = params.and_then(|list| {
                    let mut cursor = list.walk();
                    list.named_children(&mut cursor).find(|p| {
                        p.child_by_field_name("name")
                            .is_some_and(|n| text(n, source) == name)
                    })
                });
                if let Some(p) = found {
                    return Some(typed(p.child_by_field_name("type"), source));
                }
                return None;
            }
            _ => {}
        }
        if binds(parent, child, name, source) {
            return Some(Receiver::Unknown);
        }
        child = parent;
    }
    None
}

/// Whether `node` binds `name` in a payload, `|x|`, for what `child` holds.
fn binds(node: Node, child: Node, name: &str, source: &[u8]) -> bool {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|c| c.kind() == "payload" && *c != child)
        .any(|p| {
            let mut inner = p.walk();
            p.named_children(&mut inner)
                .any(|n| n.kind() == "identifier" && text(n, source) == name)
        })
}

/// The type a `const` or `var` statement gives `name`, if it declares it.
fn declares(stmt: Node, name: &str, source: &[u8], depth: u8) -> Option<Receiver> {
    if stmt.kind() != "variable_declaration" {
        return None;
    }
    let declared = stmt.named_child(0)?;
    if declared.kind() != "identifier" || text(declared, source) != name {
        return None;
    }
    if let Some(ty) = stmt.child_by_field_name("type") {
        return Some(typed(Some(ty), source));
    }
    Some(
        stmt.named_child(1)
            .map_or(Receiver::Unknown, |v| value(v, source, depth + 1)),
    )
}

fn typed(ty: Option<Node>, source: &[u8]) -> Receiver {
    ty.and_then(|t| type_name(t, source))
        .map_or(Receiver::Unknown, Receiver::Typed)
}

/// The named type a type node gives: `Foo` of `Foo`, `*Foo`, `?*const
/// Foo`, `!Foo`, `pkg.Foo`; the struct around for `Self` when it is
/// `@This()`. `None` for a slice, an array, a primitive.
fn type_name(ty: Node, source: &[u8]) -> Option<String> {
    match ty.kind() {
        "identifier" => {
            let name = text(ty, source);
            Some(this_struct(ty, name, source).unwrap_or_else(|| name.to_owned()))
        }
        "pointer_type" | "nullable_type" => {
            let mut cursor = ty.walk();
            let inner = ty
                .named_children(&mut cursor)
                .find(|c| c.kind() != "pointer_modifiers");
            type_name(inner?, source)
        }
        "error_union_type" => type_name(ty.child_by_field_name("ok")?, source),
        "field_expression" => Some(text(ty.child_by_field_name("member")?, source).to_owned()),
        "builtin_function" if text(ty, source).starts_with("@This") => struct_name(ty, source),
        _ => None,
    }
}

/// The struct around `at`, when `name` is the `const Self = @This();` it
/// declares.
fn this_struct(at: Node, name: &str, source: &[u8]) -> Option<String> {
    let mut node = at;
    while let Some(parent) = node.parent() {
        if matches!(
            parent.kind(),
            "struct_declaration" | "union_declaration" | "enum_declaration"
        ) {
            let mut cursor = parent.walk();
            let this = parent.named_children(&mut cursor).any(|c| {
                c.kind() == "variable_declaration"
                    && c.named_child(0).is_some_and(|n| text(n, source) == name)
                    && c.named_child(1)
                        .is_some_and(|v| text(v, source).starts_with("@This"))
            });
            if this {
                return struct_name(parent, source);
            }
        }
        node = parent;
    }
    None
}

/// The name a container is bound to: `Runner` of `const Runner = struct`.
fn struct_name(at: Node, source: &[u8]) -> Option<String> {
    let mut node = at;
    while let Some(parent) = node.parent() {
        if matches!(
            node.kind(),
            "struct_declaration" | "union_declaration" | "enum_declaration"
        ) && parent.kind() == "variable_declaration"
        {
            return parent.named_child(0).map(|n| text(n, source).to_owned());
        }
        node = parent;
    }
    None
}

/// What a function says it returns.
pub(super) fn returns(def: Node, source: &[u8]) -> Option<String> {
    if def.kind() != "function_declaration" {
        return None;
    }
    type_name(def.child_by_field_name("type")?, source)
}

/// The fields of the containers a Zig file declares, with their types.
pub(crate) fn fields(root: Node, source: &[u8]) -> Vec<Field> {
    let mut out = vec![];
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.kind() == "container_field"
            && let (Some(name), Some(ty)) = (
                n.child_by_field_name("name"),
                n.child_by_field_name("type")
                    .and_then(|t| type_name(t, source)),
            )
            && let Some(owner) = struct_name(n, source)
        {
            out.push(Field {
                owner,
                name: text(name, source).to_owned(),
                ty,
            });
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    out.sort_by(|a, b| (&a.owner, &a.name).cmp(&(&b.owner, &b.name)));
    out
}
