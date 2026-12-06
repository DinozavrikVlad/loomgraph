//! Go: a value's type from its declaration (`var x Foo`, a parameter, a
//! method's receiver), its literal (`Foo{}`, `&Foo{}`, `new(Foo)`) or the
//! first result of the function it comes from.

use tree_sitter::Node;

use super::{MAX_DEPTH, result};
use crate::extract::{Code, Field, Receiver, text, typed};

/// The type of the value `value` where it is written.
pub(super) fn value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
        return Receiver::Unknown;
    }
    let inner = |field: &str| {
        value
            .child_by_field_name(field)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1))
    };
    match value.kind() {
        "identifier" => variable(value, text(value, source), source, depth),
        "selector_expression" => {
            let Some(field) = value.child_by_field_name("field") else {
                return Receiver::Unknown;
            };
            match inner("operand") {
                base @ (Receiver::Typed(_)
                | Receiver::Field(..)
                | Receiver::Result(_)
                | Receiver::Pending(..)) => {
                    Receiver::Field(Box::new(base), text(field, source).to_owned())
                }
                // `pkg.Value`: a package's variable, read as one elsewhere.
                Receiver::Unchecked => Receiver::Unchecked,
                _ => Receiver::Unknown,
            }
        }
        // `xs[i]`: what the slice or the map holds.
        "index_expression" => element(inner("operand")),
        "composite_literal" | "type_assertion_expression" => {
            typed(value.child_by_field_name("type"), source, type_name)
        }
        // `&Foo{}`, `*p`; not `<-ch`, which gives what the channel holds.
        "unary_expression"
            if value
                .child_by_field_name("operator")
                .is_some_and(|o| matches!(text(o, source), "&" | "*")) =>
        {
            inner("operand")
        }
        "parenthesized_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        "call_expression" => {
            let function = value.child_by_field_name("function");
            if function.is_some_and(|f| text(f, source) == "new") {
                let arg = value
                    .child_by_field_name("arguments")
                    .and_then(|a| a.named_child(0));
                return typed(arg, source, type_name);
            }
            result(value)
        }
        _ => Receiver::Unknown,
    }
}

/// The type of `name` where `at` reads it: the nearest declaration before
/// it in the blocks around it, a parameter or receiver of the function,
/// else a package-level `var`. A name nothing declares is a package's or
/// another file's, read as one elsewhere.
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let mut child = at;
    let mut scope = source.parent(at);
    while let Some(s) = scope {
        match s.kind() {
            "statement_list" | "block" => {
                let mut cursor = s.walk();
                let last = s
                    .named_children(&mut cursor)
                    .filter(|c| c.end_byte() <= at.start_byte())
                    .filter_map(|c| declares(c, name, source, depth))
                    .last();
                if let Some(found) = last {
                    return found;
                }
            }
            "if_statement" | "expression_switch_statement" | "for_statement" => {
                let mut cursor = s.walk();
                for c in s.named_children(&mut cursor) {
                    if c == child {
                        break;
                    }
                    if c.kind() == "range_clause" {
                        let left = listed(c.child_by_field_name("left"));
                        match left.iter().position(|l| text(*l, source) == name) {
                            // `for _, x := range xs`: what `xs` holds.
                            Some(1) => {
                                return element(
                                    c.child_by_field_name("right")
                                        .map_or(Receiver::Unknown, |r| value(r, source, depth + 1)),
                                );
                            }
                            Some(_) => return Receiver::Unknown,
                            None => {}
                        }
                    } else if c.kind() == "for_clause" {
                        if let Some(found) = c
                            .child_by_field_name("initializer")
                            .and_then(|i| declares(i, name, source, depth))
                        {
                            return found;
                        }
                    } else if let Some(found) = declares(c, name, source, depth) {
                        return found;
                    }
                }
            }
            "type_switch_statement" => {
                if s.child_by_field_name("alias")
                    .is_some_and(|a| mentions(a, name, source))
                {
                    return Receiver::Unknown;
                }
            }
            "func_literal" | "function_declaration" | "method_declaration" => {
                for field in ["receiver", "parameters", "result"] {
                    if let Some(found) = s
                        .child_by_field_name(field)
                        .and_then(|p| parameter(p, name, source))
                    {
                        return found;
                    }
                }
            }
            "source_file" => {
                let mut cursor = s.walk();
                let found = s
                    .named_children(&mut cursor)
                    .find_map(|c| declares(c, name, source, depth));
                return found.unwrap_or(Receiver::Unchecked);
            }
            _ => {}
        }
        child = s;
        scope = source.parent(s);
    }
    Receiver::Unchecked
}

/// The type a parameter list gives `name`, if it lists it.
fn parameter<'t>(list: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
    let mut cursor = list.walk();
    for p in list.named_children(&mut cursor) {
        let mut inner = p.walk();
        if p.children_by_field_name("name", &mut inner)
            .any(|n| text(n, source) == name)
        {
            let ty = p
                .child_by_field_name("type")
                .and_then(|t| type_name(t, source));
            return Some(match (p.kind(), ty) {
                ("parameter_declaration", Some(ty)) => Receiver::Typed(ty),
                ("variadic_parameter_declaration", Some(ty)) => Receiver::Typed(format!("[]{ty}")),
                _ => Receiver::Unknown,
            });
        }
    }
    None
}

/// The type statement `node` gives `name`, if it declares it: a `var`, or
/// `:=`. Of `a, err := f()`, `a` is `f`'s first result and `err` is no
/// type known here.
fn declares<'t>(node: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let (names, ty, values): (Vec<Node>, Option<Node>, Vec<Node>) = match node.kind() {
        "var_declaration" => {
            let mut cursor = node.walk();
            let specs: Vec<Node> = node
                .named_children(&mut cursor)
                .flat_map(|c| {
                    if c.kind() == "var_spec_list" {
                        let mut inner = c.walk();
                        c.named_children(&mut inner).collect()
                    } else {
                        vec![c]
                    }
                })
                .collect();
            return specs
                .into_iter()
                .filter(|s| s.kind() == "var_spec")
                .find_map(|s| declares(s, name, source, depth));
        }
        "var_spec" => {
            let mut cursor = node.walk();
            let names = node.children_by_field_name("name", &mut cursor).collect();
            (
                names,
                node.child_by_field_name("type"),
                listed(node.child_by_field_name("value")),
            )
        }
        "short_var_declaration" => (
            listed(node.child_by_field_name("left")),
            None,
            listed(node.child_by_field_name("right")),
        ),
        _ => return None,
    };
    let at = names.iter().position(|n| text(*n, source) == name)?;
    if ty.is_some() {
        return Some(typed(ty, source, type_name));
    }
    Some(match values.as_slice() {
        [one] if names.len() > 1 => {
            if at == 0 && one.kind() == "call_expression" {
                value(*one, source, depth + 1)
            } else {
                Receiver::Unknown
            }
        }
        _ => values
            .get(at)
            .map_or(Receiver::Unknown, |v| value(*v, source, depth + 1)),
    })
}

fn listed(list: Option<Node>) -> Vec<Node> {
    let Some(list) = list else { return vec![] };
    if list.kind() != "expression_list" {
        return vec![list];
    }
    let mut cursor = list.walk();
    list.named_children(&mut cursor).collect()
}

fn mentions<'t>(node: Node<'t>, name: &str, source: &Code<'t>) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == "identifier" {
            if text(n, source) == name {
                return true;
            }
        } else {
            let mut cursor = n.walk();
            stack.extend(n.named_children(&mut cursor));
        }
    }
    false
}

/// What a slice, an array or a map holds: its field `[]`, which a named
/// type such as `type list []*Foo` declares and `[]Foo` gives itself.
fn element(of: Receiver) -> Receiver {
    match of {
        Receiver::Typed(_) | Receiver::Field(..) | Receiver::Result(_) | Receiver::Pending(..) => {
            Receiver::Field(Box::new(of), "[]".to_owned())
        }
        _ => Receiver::Unknown,
    }
}

/// The named type a type node gives: `Foo` of `Foo`, `*Foo`, `pkg.Foo`,
/// `Foo[T]`; `[]Foo` for a slice, an array or a map of `Foo` values.
/// `None` for a function, a channel, an interface or a struct written in
/// place, and a collection of those.
fn type_name<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    let mut held = 0;
    let name = loop {
        ty = match ty.kind() {
            "slice_type" | "array_type" => {
                held += 1;
                ty.child_by_field_name("element")?
            }
            "map_type" => {
                held += 1;
                ty.child_by_field_name("value")?
            }
            "type_identifier" => break text(ty, source),
            "pointer_type" | "parenthesized_type" => ty.named_child(0)?,
            "generic_type" => ty.child_by_field_name("type")?,
            "qualified_type" => break text(ty.child_by_field_name("name")?, source),
            _ => return None,
        };
    };
    Some(format!("{}{name}", "[]".repeat(held)))
}

/// What a function returns, the first of its results; a named type, its
/// own value, which a conversion `Foo(x)` gives.
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    match def.kind() {
        "function_declaration" | "method_declaration" => {
            let result = def.child_by_field_name("result")?;
            if result.kind() == "parameter_list" {
                let first = result.named_child(0)?;
                type_name(first.child_by_field_name("type")?, source)
            } else {
                type_name(result, source)
            }
        }
        "type_spec" => Some(text(def.child_by_field_name("name")?, source).to_owned()),
        _ => None,
    }
}

/// The fields of the structs a Go file declares; an embedded field is
/// named after its type.
pub(crate) fn fields<'t>(root: Node<'t>, source: &Code<'t>) -> Vec<Field> {
    let mut out = vec![];
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.kind() == "type_spec"
            && let Some(owner) = n.child_by_field_name("name")
            && let Some(ty) = n
                .child_by_field_name("type")
                .and_then(|t| type_name(t, source))
            && let Some(held) = ty.strip_prefix("[]")
        {
            out.push(Field {
                owner: text(owner, source).to_owned(),
                name: "[]".to_owned(),
                ty: held.to_owned(),
            });
            continue;
        }
        if n.kind() == "type_spec" {
            let (Some(owner), Some(body)) = (
                n.child_by_field_name("name"),
                n.child_by_field_name("type")
                    .filter(|t| t.kind() == "struct_type")
                    .and_then(|t| t.named_child(0)),
            ) else {
                continue;
            };
            let mut cursor = body.walk();
            for f in body.named_children(&mut cursor) {
                let Some(ty) = f
                    .child_by_field_name("type")
                    .and_then(|t| type_name(t, source))
                else {
                    continue;
                };
                let mut inner = f.walk();
                let mut names: Vec<String> = f
                    .children_by_field_name("name", &mut inner)
                    .map(|n| text(n, source).to_owned())
                    .collect();
                if names.is_empty() {
                    names.push(ty.clone());
                }
                for name in names {
                    out.push(Field {
                        owner: text(owner, source).to_owned(),
                        name,
                        ty: ty.clone(),
                    });
                }
            }
            continue;
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    out.sort_by(|a, b| (&a.owner, &a.name).cmp(&(&b.owner, &b.name)));
    out
}
