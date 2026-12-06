//! Python: a value's type from annotations (`x: Foo`, `-> Foo`) and from
//! the class a value is made of (`Foo()`).

use tree_sitter::Node;

use super::{MAX_DEPTH, MAX_NESTING, agreed, ancestor, result};
use crate::extract::{Code, Receiver, text, typed};

/// Annotations that hold the type in their first argument.
const WRAPPERS: [&str; 6] = [
    "Optional",
    "ClassVar",
    "Final",
    "Annotated",
    "Awaitable",
    "Coroutine",
];

/// Containers and other annotations that name no class of the tree.
const CONTAINERS: [&str; 22] = [
    "list",
    "dict",
    "set",
    "frozenset",
    "tuple",
    "type",
    "List",
    "Dict",
    "Set",
    "FrozenSet",
    "Tuple",
    "Type",
    "Sequence",
    "MutableSequence",
    "Iterable",
    "Iterator",
    "Mapping",
    "MutableMapping",
    "Callable",
    "Generator",
    "AsyncIterator",
    "AsyncGenerator",
];

/// The type of the value `value` where it is written.
pub(super) fn value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
        return Receiver::Unknown;
    }
    match value.kind() {
        "identifier" => match text(value, source) {
            "self" | "cls" => Receiver::Unchecked,
            name => variable(value, name, source, depth),
        },
        "attribute" => {
            let (Some(object), Some(attr)) = (
                value.child_by_field_name("object"),
                value.child_by_field_name("attribute"),
            ) else {
                return Receiver::Unknown;
            };
            if object.kind() == "identifier" && text(object, source) == "self" {
                return field(value, text(attr, source), source, depth);
            }
            // `os.path.join()`, `pkg.util.clean()`: a module's name, read
            // as one elsewhere.
            match self::value(object, source, depth + 1) {
                Receiver::Unchecked => Receiver::Unchecked,
                _ => Receiver::Unknown,
            }
        }
        "call" => {
            let Some(function) = value.child_by_field_name("function") else {
                return Receiver::Unknown;
            };
            let name = text(function, source);
            match function.kind() {
                "identifier" if name == "super" => parent(value, source),
                // `Foo()` is a `Foo`: a class is named in capitals.
                "identifier" if name.starts_with(char::is_uppercase) => {
                    Receiver::Typed(name.to_owned())
                }
                _ => result(value),
            }
        }
        "await" | "parenthesized_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| self::value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// `super()` in a method: the first class its class inherits from.
fn parent<'t>(at: Node<'t>, source: &Code<'t>) -> Receiver {
    let Some(class) = ancestor(at, source, &["class_definition"]) else {
        return Receiver::Unknown;
    };
    let base = class
        .child_by_field_name("superclasses")
        .and_then(|list| list.named_child(0));
    match base.map(|b| (b.kind(), b)) {
        Some(("identifier", b)) => Receiver::Typed(text(b, source).to_owned()),
        Some(("attribute", b)) => b
            .child_by_field_name("attribute")
            .map_or(Receiver::Unknown, |a| {
                Receiver::Typed(text(a, source).to_owned())
            }),
        _ => Receiver::Unknown,
    }
}

/// The type of `name` where `at` reads it: a parameter, else what the
/// function binds to it, else the module; a name nothing binds is a
/// module's or a built-in's, read as one elsewhere.
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let mut scope = source.parent(at);
    while let Some(s) = scope {
        match s.kind() {
            "function_definition" | "lambda" => {
                if let Some(found) = parameter(s, name, source) {
                    return found;
                }
                if let Some(body) = s.child_by_field_name("body")
                    && let Some(found) = bound(body, name, source, depth)
                {
                    return found;
                }
            }
            "list_comprehension"
            | "set_comprehension"
            | "dictionary_comprehension"
            | "generator_expression" => {
                let mut cursor = s.walk();
                let binds = s.named_children(&mut cursor).any(|c| {
                    c.kind() == "for_in_clause"
                        && c.child_by_field_name("left")
                            .is_some_and(|l| mentions(l, name, source))
                });
                if binds {
                    return Receiver::Unknown;
                }
            }
            "module" => return bound(s, name, source, depth).unwrap_or(Receiver::Unchecked),
            _ => {}
        }
        scope = source.parent(s);
    }
    Receiver::Unchecked
}

/// The type a parameter of `function` named `name` is annotated with:
/// `Unknown` for one without an annotation, `None` for no such parameter.
fn parameter<'t>(function: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
    let params = function.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        let (own, ty) = match p.kind() {
            "identifier" => (Some(p), None),
            "typed_parameter" => (p.named_child(0), p.child_by_field_name("type")),
            "default_parameter" => (p.child_by_field_name("name"), None),
            "typed_default_parameter" => {
                (p.child_by_field_name("name"), p.child_by_field_name("type"))
            }
            _ => {
                if mentions(p, name, source) {
                    return Some(Receiver::Unknown);
                }
                continue;
            }
        };
        if own.is_some_and(|o| o.kind() == "identifier" && text(o, source) == name) {
            return Some(typed(ty, source, type_name));
        }
    }
    None
}

/// What the scope `body` binds to `name`, not looking into the functions
/// and classes inside it: an import or a class is read as a name
/// elsewhere, a `def` or a loop variable has no type here; an annotation
/// decides over the values assigned.
fn bound<'t>(body: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
    let mut annotated = vec![];
    let mut values = vec![];
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        let named = |field: &str| {
            n.child_by_field_name(field)
                .is_some_and(|f| f.kind() == "identifier" && text(f, source) == name)
        };
        match n.kind() {
            "function_definition" | "class_definition" if n != body => {
                if named("name") {
                    return Some(if n.kind() == "class_definition" {
                        Receiver::Unchecked
                    } else {
                        decorated(n, source, depth)
                    });
                }
                continue;
            }
            "lambda" => continue,
            "import_statement"
            | "import_from_statement"
            | "global_statement"
            | "nonlocal_statement"
                if binds_import(n, name, source) =>
            {
                return Some(Receiver::Unchecked);
            }
            "assignment" => {
                if let Some(left) = n.child_by_field_name("left") {
                    if left.kind() == "identifier" && text(left, source) == name {
                        if let Some(ty) = n.child_by_field_name("type") {
                            annotated.push(typed(Some(ty), source, type_name));
                        } else if let Some(right) = innermost(n) {
                            values.push(right);
                        }
                    } else if left.kind() != "attribute"
                        && left.kind() != "subscript"
                        && mentions(left, name, source)
                    {
                        // Taken apart from a tuple.
                        values.push(n);
                    }
                }
            }
            "named_expression" if named("name") => {
                if let Some(v) = n.child_by_field_name("value") {
                    values.push(v);
                }
            }
            "for_statement" | "for_in_clause" => {
                if n.child_by_field_name("left")
                    .is_some_and(|l| mentions(l, name, source))
                {
                    return Some(Receiver::Unknown);
                }
            }
            "as_pattern_target" if mentions(n, name, source) => {
                // `except Error as e`: an `Error`.
                let caught = source
                    .parent(n)
                    .filter(|p| {
                        source
                            .parent(*p)
                            .is_some_and(|c| c.kind() == "except_clause")
                    })
                    .and_then(|p| p.named_child(0))
                    .filter(|c| matches!(c.kind(), "identifier" | "attribute"));
                annotated.push(typed(caught, source, type_name));
            }
            _ => {}
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    if !annotated.is_empty() {
        return Some(agreed(annotated.into_iter()));
    }
    if values.is_empty() {
        return None;
    }
    Some(agreed(values.into_iter().map(|v| {
        if v.kind() == "assignment" {
            Receiver::Unknown
        } else {
            value(v, source, depth + 1)
        }
    })))
}

/// What the name of function `def` holds: what its outermost decorator
/// returns when it is called, `@click.group()`, and gives what that
/// returns the function; else the function, which has no type here.
fn decorated<'t>(def: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    let decorator = source
        .parent(def)
        .filter(|p| p.kind() == "decorated_definition")
        .and_then(|p| {
            let mut cursor = p.walk();
            p.named_children(&mut cursor)
                .find(|c| c.kind() == "decorator")
        })
        .and_then(|d| d.named_child(0))
        .filter(|e| e.kind() == "call");
    decorator.map_or(Receiver::Unknown, |call| value(call, source, depth + 1))
}

/// The value at the end of `a = b = Foo()`.
fn innermost(assignment: Node) -> Option<Node> {
    let mut right = assignment.child_by_field_name("right")?;
    while right.kind() == "assignment" {
        right = right.child_by_field_name("right")?;
    }
    Some(right)
}

/// Whether an import, `global` or `nonlocal` statement binds `name`.
fn binds_import<'t>(statement: Node<'t>, name: &str, source: &Code<'t>) -> bool {
    let mut cursor = statement.walk();
    statement.named_children(&mut cursor).any(|c| {
        if statement.kind() != "import_statement" && statement.kind() != "import_from_statement" {
            return c.kind() == "identifier" && text(c, source) == name;
        }
        if statement
            .child_by_field_name("module_name")
            .is_some_and(|m| m == c)
        {
            return false;
        }
        let bound = match c.kind() {
            "aliased_import" => c.child_by_field_name("alias"),
            "dotted_name" => c.named_child(0),
            _ => None,
        };
        bound.is_some_and(|b| text(b, source) == name)
    })
}

/// Whether the identifiers of `pattern` include `name`.
fn mentions<'t>(pattern: Node<'t>, name: &str, source: &Code<'t>) -> bool {
    let mut stack = vec![pattern];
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

/// The type of `self.name` in the class around `at`: a class-level
/// annotation or value, a property's return annotation, else what its
/// methods assign to `self.name`.
fn field<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let Some(body) =
        ancestor(at, source, &["class_definition"]).and_then(|c| c.child_by_field_name("body"))
    else {
        return Receiver::Unknown;
    };
    let mut annotated = vec![];
    let mut values = vec![];
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        let (decorated, def) = match member.kind() {
            "decorated_definition" => (true, member.child_by_field_name("definition")),
            _ => (false, Some(member)),
        };
        let Some(def) = def else { continue };
        match def.kind() {
            "expression_statement" => {
                let Some(a) = def.named_child(0).filter(|a| a.kind() == "assignment") else {
                    continue;
                };
                if a.child_by_field_name("left")
                    .is_some_and(|l| l.kind() == "identifier" && text(l, source) == name)
                {
                    if let Some(ty) = a.child_by_field_name("type") {
                        annotated.push(typed(Some(ty), source, type_name));
                    } else if let Some(right) = innermost(a) {
                        values.push(right);
                    }
                }
            }
            "function_definition" => {
                if decorated
                    && def
                        .child_by_field_name("name")
                        .is_some_and(|n| text(n, source) == name)
                {
                    // A property: what it returns.
                    return typed(def.child_by_field_name("return_type"), source, type_name);
                }
                let Some(inner) = def.child_by_field_name("body") else {
                    continue;
                };
                let mut stack = vec![inner];
                while let Some(n) = stack.pop() {
                    if n.kind() == "class_definition" {
                        continue;
                    }
                    if n.kind() == "assignment"
                        && n.child_by_field_name("left")
                            .is_some_and(|l| is_self_attribute(l, name, source))
                    {
                        if let Some(ty) = n.child_by_field_name("type") {
                            annotated.push(typed(Some(ty), source, type_name));
                        } else if let Some(right) = innermost(n) {
                            values.push(right);
                        }
                    }
                    let mut inner = n.walk();
                    stack.extend(n.named_children(&mut inner));
                }
            }
            _ => {}
        }
    }
    if !annotated.is_empty() {
        return agreed(annotated.into_iter());
    }
    agreed(values.into_iter().map(|v| value(v, source, depth + 1)))
}

fn is_self_attribute<'t>(node: Node<'t>, name: &str, source: &Code<'t>) -> bool {
    node.kind() == "attribute"
        && node
            .child_by_field_name("object")
            .is_some_and(|o| o.kind() == "identifier" && text(o, source) == "self")
        && node
            .child_by_field_name("attribute")
            .is_some_and(|a| text(a, source) == name)
}

/// The class an annotation names: `Foo` of `Foo`, `mod.Foo`, `"Foo"`,
/// `Optional[Foo]`, `Foo | None`; `self` for `Self`. `None` for a
/// container, a union of classes or no class, and for an annotation nested
/// deeper than `MAX_NESTING` or type variables bound to each other.
pub(super) fn type_name<'t>(ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    nested_type_name(ty, source, 0)
}

fn nested_type_name<'t>(ty: Node<'t>, source: &Code<'t>, depth: usize) -> Option<String> {
    if depth > MAX_NESTING {
        return None;
    }
    let type_name = |ty: Node<'t>, source: &Code<'t>| nested_type_name(ty, source, depth + 1);
    match ty.kind() {
        "type" | "parenthesized_expression" => type_name(ty.named_child(0)?, source),
        "identifier" => match text(ty, source) {
            "Self" => Some("self".to_owned()),
            "None" | "Any" | "object" => None,
            name => match type_var(ty, name, source) {
                Some(bound) => type_name(bound?, source),
                None => Some(name.to_owned()),
            },
        },
        "attribute" => type_name(ty.child_by_field_name("attribute")?, source),
        "string" => {
            let mut cursor = ty.walk();
            let content = ty
                .named_children(&mut cursor)
                .find(|c| c.kind() == "string_content")?;
            let name = text(content, source).trim();
            name.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
                .then(|| name.rsplit('.').next().unwrap_or(name).to_owned())
                .filter(|n| !n.is_empty())
        }
        "generic_type" | "subscript" => {
            let (base, args) = if ty.kind() == "subscript" {
                (
                    ty.child_by_field_name("value")?,
                    subscripts(ty, "subscript"),
                )
            } else {
                let base = ty.named_child(0)?;
                let mut cursor = ty.walk();
                let params = ty
                    .named_children(&mut cursor)
                    .find(|c| c.kind() == "type_parameter");
                let args = params.map_or_else(Vec::new, |p| {
                    let mut inner = p.walk();
                    p.named_children(&mut inner).collect()
                });
                (base, args)
            };
            let base = match base.kind() {
                "attribute" => base.child_by_field_name("attribute")?,
                _ => base,
            };
            match text(base, source) {
                "Union" => one_of(args, source, depth + 1),
                // What calling it returns: `@click.group()` gives a `Group`.
                "Callable" => type_name(*args.last()?, source),
                w if WRAPPERS.contains(&w) => type_name(*args.first()?, source),
                c if CONTAINERS.contains(&c) => None,
                name => Some(name.to_owned()),
            }
        }
        "binary_operator" => one_of(
            [
                ty.child_by_field_name("left"),
                ty.child_by_field_name("right"),
            ]
            .into_iter()
            .flatten()
            .collect(),
            source,
            depth + 1,
        ),
        _ => None,
    }
}

fn subscripts<'t>(node: Node<'t>, field: &str) -> Vec<Node<'t>> {
    let mut cursor = node.walk();
    node.children_by_field_name(field, &mut cursor).collect()
}

/// `Some(bound)` when `name` at `at` is a `TypeVar` the file declares at
/// its top: `T = TypeVar("T", bound=Base)` is a `Base`, `Some(None)` for
/// one with no bound; `None` for a name that is no `TypeVar` here.
#[expect(
    clippy::option_option,
    reason = "not a type variable, one with no bound, or its bound"
)]
fn type_var<'t>(at: Node<'t>, name: &str, source: &Code<'t>) -> Option<Option<Node<'t>>> {
    let mut module = at;
    while let Some(p) = source.parent(module) {
        module = p;
    }
    let mut cursor = module.walk();
    let statements: Vec<Node> = module.named_children(&mut cursor).collect();
    statements.into_iter().find_map(|s| {
        let assignment = s.named_child(0).filter(|a| a.kind() == "assignment")?;
        let left = assignment.child_by_field_name("left")?;
        let call = assignment
            .child_by_field_name("right")
            .filter(|r| r.kind() == "call")?;
        let function = call.child_by_field_name("function")?;
        let function = match function.kind() {
            "attribute" => function.child_by_field_name("attribute")?,
            _ => function,
        };
        if text(left, source) != name || text(function, source) != "TypeVar" {
            return None;
        }
        let args = call.child_by_field_name("arguments")?;
        let mut cursor = args.walk();
        let bound = args
            .named_children(&mut cursor)
            .filter(|a| a.kind() == "keyword_argument")
            .find(|a| {
                a.child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == "bound")
            })
            .and_then(|a| a.child_by_field_name("value"));
        Some(bound)
    })
}

/// The one class of a union whose other members are `None`, or that all
/// its members name: `Group | Callable[..., Group]`.
fn one_of<'t>(members: Vec<Node<'t>>, source: &Code<'t>, depth: usize) -> Option<String> {
    let mut flat = vec![];
    let mut stack = members;
    while let Some(m) = stack.pop() {
        match m.kind() {
            "type" => stack.extend(m.named_child(0)),
            "binary_operator" => stack.extend(
                [
                    m.child_by_field_name("left"),
                    m.child_by_field_name("right"),
                ]
                .into_iter()
                .flatten(),
            ),
            "none" => {}
            "identifier" if text(m, source) == "None" => {}
            _ => flat.push(m),
        }
    }
    let names: Vec<Option<String>> = flat
        .into_iter()
        .map(|m| nested_type_name(m, source, depth))
        .collect();
    match &names[..] {
        [first, rest @ ..] if rest.iter().all(|n| n == first) => first.clone(),
        _ => None,
    }
}

/// What a function says it returns; a class, its own instance.
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    match def.kind() {
        "function_definition" => type_name(def.child_by_field_name("return_type")?, source),
        "class_definition" => Some(text(def.child_by_field_name("name")?, source).to_owned()),
        _ => None,
    }
}
