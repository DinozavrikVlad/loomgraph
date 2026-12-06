//! The type of the value a method is called on, in languages whose
//! variables say it: Java, C#, PHP, Ruby, Rust, Python, Go, TypeScript,
//! Kotlin, Dart, Swift, Scala, Groovy, Lua, Elixir and Zig.
//! `writer.write()` lands on a
//! method of `writer`'s declared type, or nowhere: a method of the same name
//! on some other type is a guess.

use tree_sitter::Node;

use crate::extract::{Code, Field, Receiver, text};
use crate::lang::Lang;

mod dart;
mod elixir;
mod go;
mod groovy;
pub(crate) mod kotlin;
mod lua;
mod python;
mod scala;
pub(crate) mod swift;
mod typescript;
mod zig;

pub(crate) use go::fields as go_fields;
pub(crate) use zig::fields as zig_fields;

/// How many steps reading a value's type may take before it gives up as
/// `Unknown`; a step goes from a value to the one it rests on, a variable
/// to what it was given or `a.b` to `a`. It keeps a long chain cheap and
/// ends one that leads back to itself.
const MAX_DEPTH: u8 = 4;

/// How deep a type is read where each step needs what the steps inside
/// give: no code nests a type this deep, and a file that does is read as
/// no type rather than overflowing the stack.
const MAX_NESTING: usize = 64;

/// What the call at `call` is made on.
pub(crate) fn of<'t>(lang: Lang, call: Node<'t>, source: &Code<'t>) -> Receiver {
    // `f(x)` where `f` is a local closure or a parameter: no definition
    // fits. In a macro's tokens, `format!("{}", f(x))`, the call is `f`.
    let bare = match call.kind() {
        "call_expression" => call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "identifier"),
        "identifier"
            if source
                .parent(call)
                .is_some_and(|p| p.kind() == "token_tree") =>
        {
            Some(call)
        }
        _ => None,
    };
    if lang == Lang::Rust
        && let Some(f) = bare
        && rust_local(f, f.utf8_text(source).unwrap_or_default(), source)
    {
        return Receiver::Unknown;
    }
    let value = match lang {
        Lang::Java if call.kind() == "method_invocation" => call.child_by_field_name("object"),
        Lang::CSharp if call.kind() == "invocation_expression" => call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "member_access_expression")
            .and_then(|f| f.child_by_field_name("expression")),
        Lang::Php
            if matches!(
                call.kind(),
                "member_call_expression" | "nullsafe_member_call_expression"
            ) =>
        {
            call.child_by_field_name("object")
        }
        Lang::Ruby if call.kind() == "call" => call.child_by_field_name("receiver"),
        Lang::Rust if call.kind() == "call_expression" => call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "field_expression")
            .and_then(|f| f.child_by_field_name("value")),
        Lang::Python if call.kind() == "call" => call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "attribute")
            .and_then(|f| f.child_by_field_name("object")),
        Lang::Go if call.kind() == "call_expression" => call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "selector_expression")
            .and_then(|f| f.child_by_field_name("operand")),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript if call.kind() == "call_expression" => call
            .child_by_field_name("function")
            .filter(|f| f.kind() == "member_expression")
            .and_then(|f| f.child_by_field_name("object")),
        Lang::Kotlin if call.kind() == "call_expression" => return kotlin::of(call, source),
        Lang::Dart if call.kind() == "call_expression" => return dart::of(call, source),
        Lang::Swift if call.kind() == "call_expression" => return swift::of(call, source),
        Lang::Scala if call.kind() == "call_expression" => return scala::of(call, source),
        Lang::Groovy => return groovy::of(call, source),
        Lang::Lua => return lua::of(call, source),
        Lang::Elixir => return elixir::of(call, source),
        Lang::Zig if call.kind() == "call_expression" => return zig::of(call, source),
        _ => None,
    };
    let Some(value) = value else {
        return Receiver::Unchecked;
    };
    match lang {
        Lang::Java | Lang::CSharp => java_like(lang, value, source),
        Lang::Php => php(value, source),
        Lang::Ruby => ruby(value, source),
        Lang::Rust => match value.kind() {
            "self" => Receiver::Unchecked,
            _ => rust_value(value, source, 0),
        },
        Lang::Python => python::value(value, source, 0),
        Lang::Go => go::value(value, source, 0),
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => typescript::value(value, source, 0),
        _ => Receiver::Unchecked,
    }
}

/// The type of the value a Java or C# method is called on.
fn java_like<'t>(lang: Lang, value: Node<'t>, source: &Code<'t>) -> Receiver {
    let this = |n: Option<Node>| n.is_some_and(|n| text(n, source) == "this");
    match value.kind() {
        "this" | "super" | "base" => Receiver::Unchecked,
        "identifier" => match declared(lang, value, text(value, source), false, source) {
            Some(found) => found,
            // `Strings.trim()`: a type, read as one elsewhere.
            None if text(value, source).starts_with(char::is_uppercase) => Receiver::Unchecked,
            None => Receiver::Unknown,
        },
        "field_access" if this(value.child_by_field_name("object")) => value
            .child_by_field_name("field")
            .and_then(|f| declared(lang, value, text(f, source), true, source))
            .unwrap_or(Receiver::Unknown),
        "member_access_expression" if this(value.child_by_field_name("expression")) => value
            .child_by_field_name("name")
            .and_then(|f| declared(lang, value, text(f, source), true, source))
            .unwrap_or(Receiver::Unknown),
        "object_creation_expression" => typed(lang, value.child_by_field_name("type"), source),
        "method_invocation" | "invocation_expression" => result(value),
        "parenthesized_expression" => value
            .named_child(0)
            .filter(|n| n.kind() == "object_creation_expression")
            .map_or(Receiver::Unknown, |n| {
                typed(lang, n.child_by_field_name("type"), source)
            }),
        // Generic names (`List<T>.Empty`), qualified names and
        // predefined types are types too.
        "generic_name" | "qualified_name" | "predefined_type" | "alias_qualified_name"
            if lang == Lang::CSharp =>
        {
            Receiver::Unchecked
        }
        _ => Receiver::Unknown,
    }
}

/// The type a type node names: `Foo` in `Foo`, `a.b.Foo`, `Foo<T>`,
/// `Foo?`; `Unknown` for an array, a tuple or a built-in type.
fn typed<'t>(lang: Lang, ty: Option<Node<'t>>, source: &Code<'t>) -> Receiver {
    type_name(lang, ty, source).map_or(Receiver::Unknown, Receiver::Typed)
}

fn type_name<'t>(lang: Lang, ty: Option<Node<'t>>, source: &Code<'t>) -> Option<String> {
    let mut ty = ty?;
    let text = |n: Node| n.utf8_text(source).unwrap_or_default().to_owned();
    loop {
        ty = match (lang, ty.kind()) {
            (Lang::Java, "type_identifier") | (Lang::CSharp, "identifier") => {
                return Some(text(ty));
            }
            (Lang::Java, "generic_type") | (Lang::Php, "optional_type") => ty.named_child(0)?,
            // `Outer.Inner`: the qualifier stays, to tell `Rack::Request` from
            // the tree's `Sinatra::Request`.
            (Lang::Java, "scoped_type_identifier") => {
                return Some(qualified(&text(ty.named_child(0)?), &text(last(ty)?)));
            }
            (Lang::CSharp, "generic_name") => return ty.named_child(0).map(text),
            // The name after the last `.` is a simple name: one step.
            (Lang::CSharp, "qualified_name") => {
                return Some(qualified(
                    &text(ty.child_by_field_name("qualifier")?),
                    &type_name(lang, ty.child_by_field_name("name"), source)?,
                ));
            }
            (Lang::CSharp, "alias_qualified_name") => ty.child_by_field_name("name")?,
            (Lang::CSharp, "nullable_type") => ty.child_by_field_name("type")?,
            (Lang::Php, "named_type") => {
                let name = ty.named_child(0)?;
                return match name.kind() {
                    "name" => Some(text(name)),
                    "qualified_name" => Some(text(last(name)?)),
                    _ => None,
                };
            }
            _ => return None,
        };
    }
}

/// The declaration of `name` seen from `at`: a local, a parameter or a
/// field of the class it sits in, the innermost first. `None` when
/// nothing in the file declares it.
fn declared<'t>(
    lang: Lang,
    at: Node<'t>,
    name: &str,
    fields: bool,
    source: &Code<'t>,
) -> Option<Receiver> {
    let mut scope = source.parent(at);
    while let Some(s) = scope {
        let class = matches!(
            s.kind(),
            "class_body" | "enum_body" | "interface_body" | "declaration_list"
        );
        if (!fields || class)
            && let Some(found) = in_scope(lang, s, name, class, source)
        {
            return Some(found);
        }
        scope = source.parent(s);
    }
    None
}

/// The declaration of `name` that the node `scope` holds itself, among its
/// children, or among the parameters it lists.
fn in_scope<'t>(
    lang: Lang,
    scope: Node<'t>,
    name: &str,
    class: bool,
    source: &Code<'t>,
) -> Option<Receiver> {
    let mut nodes = vec![scope];
    let mut cursor = scope.walk();
    for child in scope.named_children(&mut cursor) {
        nodes.push(child);
        if matches!(
            child.kind(),
            "formal_parameters"
                | "parameter_list"
                | "resource_specification"
                | "inferred_parameters"
                | "variable_declaration"
        ) {
            let mut inner = child.walk();
            nodes.extend(child.named_children(&mut inner));
        }
    }
    // `x -> x.run()`: a parameter whose type the compiler infers.
    if scope.kind() == "lambda_expression" {
        let params = scope.child_by_field_name("parameters");
        let inferred = nodes.iter().chain(params.as_ref()).any(|n| {
            n.kind() == "identifier"
                && text(*n, source) == name
                && Some(*n) != scope.child_by_field_name("body")
        });
        if inferred {
            return Some(Receiver::Unknown);
        }
    }
    for node in nodes {
        // A class scope holds fields; a method's, locals and parameters.
        let field = matches!(
            node.kind(),
            "field_declaration" | "constant_declaration" | "property_declaration"
        );
        if class != field && node != scope {
            continue;
        }
        if let Some(found) = declares(lang, node, name, source) {
            return Some(found);
        }
    }
    None
}

/// The type `node` gives `name`, if `node` declares it.
fn declares<'t>(lang: Lang, node: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
    let named = |n: Option<Node>| n.is_some_and(|n| text(n, source) == name);
    match node.kind() {
        // Java: `Foo x = …;`, `var x = new Foo();`, a field.
        "local_variable_declaration" | "field_declaration" | "constant_declaration"
            if lang == Lang::Java =>
        {
            let mut cursor = node.walk();
            let declarator = node
                .children_by_field_name("declarator", &mut cursor)
                .find(|d| named(d.child_by_field_name("name")))?;
            Some(with_value(
                lang,
                node.child_by_field_name("type"),
                declarator.child_by_field_name("value"),
                source,
            ))
        }
        // C#: the declaration under a local or a field statement.
        "local_declaration_statement" | "field_declaration" | "event_field_declaration" => {
            let mut cursor = node.walk();
            let declaration = node
                .named_children(&mut cursor)
                .find(|c| c.kind() == "variable_declaration")?;
            declares(lang, declaration, name, source)
        }
        "variable_declaration" => {
            let mut cursor = node.walk();
            let declarator = node.named_children(&mut cursor).find(|d| {
                d.kind() == "variable_declarator" && named(d.child_by_field_name("name"))
            })?;
            let mut inner = declarator.walk();
            let value = declarator
                .named_children(&mut inner)
                .find(|c| Some(*c) != declarator.child_by_field_name("name"));
            Some(with_value(
                lang,
                node.child_by_field_name("type"),
                value,
                source,
            ))
        }
        "formal_parameter"
        | "resource"
        | "enhanced_for_statement"
        | "parameter"
        | "property_declaration"
        | "catch_declaration"
            if named(node.child_by_field_name("name")) =>
        {
            let value = node.child_by_field_name("value");
            Some(with_value(
                lang,
                node.child_by_field_name("type"),
                value,
                source,
            ))
        }
        "foreach_statement" if named(node.child_by_field_name("left")) => {
            Some(typed(lang, node.child_by_field_name("type"), source))
        }
        // `catch (IOException | Error e)` or `catch (Foo e)`.
        "catch_formal_parameter" if named(node.child_by_field_name("name")) => {
            let mut cursor = node.walk();
            let ty = node
                .named_children(&mut cursor)
                .find(|c| c.kind() == "catch_type")
                .filter(|t| t.named_child_count() == 1)
                .and_then(|t| t.named_child(0));
            Some(typed(lang, ty, source))
        }
        "spread_parameter" => {
            let mut cursor = node.walk();
            let declares_it = node
                .named_children(&mut cursor)
                .any(|c| c.kind() == "variable_declarator" && named(c.child_by_field_name("name")));
            declares_it.then_some(Receiver::Unknown)
        }
        _ => None,
    }
}

/// The type written, or for `var` the type the value is made of.
fn with_value<'t>(
    lang: Lang,
    ty: Option<Node<'t>>,
    value: Option<Node<'t>>,
    source: &Code<'t>,
) -> Receiver {
    let inferred = ty.is_some_and(|t| {
        t.kind() == "implicit_type"
            || (t.kind() == "type_identifier" && t.utf8_text(source).ok() == Some("var"))
    });
    if !inferred {
        return typed(lang, ty, source);
    }
    match value {
        Some(v) if v.kind() == "object_creation_expression" => {
            typed(lang, v.child_by_field_name("type"), source)
        }
        Some(v) if matches!(v.kind(), "method_invocation" | "invocation_expression") => result(v),
        _ => Receiver::Unknown,
    }
}

// PHP

/// `$x->run()`: a parameter's type, or `new Foo()` assigned to `$x` in the
/// same function. `$this->x->run()`: the declared type of property `x`.
fn php<'t>(value: Node<'t>, source: &Code<'t>) -> Receiver {
    match value.kind() {
        "variable_name" if text(value, source) == "$this" => Receiver::Unchecked,
        "variable_name" => php_variable(value, text(value, source), source),
        "member_access_expression"
            if value
                .child_by_field_name("object")
                .is_some_and(|o| text(o, source) == "$this") =>
        {
            value
                .child_by_field_name("name")
                .filter(|n| n.kind() == "name")
                .map_or(Receiver::Unknown, |n| {
                    php_property(value, text(n, source), source)
                })
        }
        "object_creation_expression" => php_new(value, source),
        kind if PHP_CALLS.contains(&kind) => result(value),
        "parenthesized_expression" => value
            .named_child(0)
            .filter(|n| n.kind() == "object_creation_expression")
            .map_or(Receiver::Unknown, |n| php_new(n, source)),
        _ => Receiver::Unknown,
    }
}

const PHP_CALLS: [&str; 4] = [
    "member_call_expression",
    "nullsafe_member_call_expression",
    "scoped_call_expression",
    "function_call_expression",
];

const PHP_FUNCTIONS: [&str; 4] = [
    "method_declaration",
    "function_definition",
    "anonymous_function",
    "arrow_function",
];

fn php_variable<'t>(at: Node<'t>, var: &str, source: &Code<'t>) -> Receiver {
    let mut scope = source.parent(at);
    while let Some(f) = scope {
        if !PHP_FUNCTIONS.contains(&f.kind()) {
            scope = source.parent(f);
            continue;
        }
        if let Some(params) = f.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            if let Some(p) = params.named_children(&mut cursor).find(|p| {
                p.child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == var)
            }) {
                return typed(Lang::Php, p.child_by_field_name("type"), source);
            }
        }
        let values = assigned(f, &PHP_FUNCTIONS, |left| {
            left.kind() == "variable_name" && text(left, source) == var
        });
        if !values.is_empty() {
            return agreed(values.into_iter().map(|v| match v.kind() {
                "object_creation_expression" => php_new(v, source),
                kind if PHP_CALLS.contains(&kind) => result(v),
                _ => Receiver::Unknown,
            }));
        }
        // A closure sees the variables of the function around it.
        if !matches!(f.kind(), "anonymous_function" | "arrow_function") {
            return Receiver::Unknown;
        }
        scope = source.parent(f);
    }
    Receiver::Unknown
}

/// The declared type of property `name` of the class `at` sits in: a typed
/// property or a promoted constructor parameter.
fn php_property<'t>(at: Node<'t>, name: &str, source: &Code<'t>) -> Receiver {
    let var = format!("${name}");
    let Some(body) = ancestor(at, source, &["declaration_list"]) else {
        return Receiver::Unknown;
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "property_declaration" => {
                let mut inner = member.walk();
                let declares_it = member.named_children(&mut inner).any(|e| {
                    e.kind() == "property_element"
                        && e.child_by_field_name("name")
                            .is_some_and(|n| text(n, source) == var)
                });
                if declares_it {
                    return typed(Lang::Php, member.child_by_field_name("type"), source);
                }
            }
            "method_declaration"
                if member
                    .child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == "__construct") =>
            {
                let Some(params) = member.child_by_field_name("parameters") else {
                    continue;
                };
                let mut inner = params.walk();
                if let Some(p) = params.named_children(&mut inner).find(|p| {
                    p.kind() == "property_promotion_parameter"
                        && p.child_by_field_name("name")
                            .is_some_and(|n| text(n, source) == var)
                }) {
                    return typed(Lang::Php, p.child_by_field_name("type"), source);
                }
            }
            _ => {}
        }
    }
    Receiver::Unknown
}

fn php_new<'t>(node: Node<'t>, source: &Code<'t>) -> Receiver {
    let mut cursor = node.walk();
    let class = node
        .named_children(&mut cursor)
        .find(|c| matches!(c.kind(), "name" | "qualified_name"));
    let name = class.and_then(|c| {
        if c.kind() == "name" {
            return Some(c);
        }
        last(c)
    });
    name.and_then(|n| n.utf8_text(source).ok())
        .filter(|n| !matches!(*n, "self" | "static" | "parent"))
        .map_or(Receiver::Unknown, |n| Receiver::Typed(n.to_owned()))
}

// Rust

/// Wrappers a method call sees through: `Box<Foo>`, `Rc<Foo>` and `Arc<Foo>`
/// deref to `Foo`; a `Result<Foo, E>` or an `Option<Foo>` is a `Foo` once
/// `?`, `unwrap()` or `expect()` takes it out, and no `Foo` method is
/// called on the wrapper itself.
const RUST_WRAPPERS: [&str; 5] = ["Box", "Rc", "Arc", "Result", "Option"];

/// Methods that give the value inside a `Result` or an `Option`, the value
/// itself, or a wrapper of the same value that `?` or a deref opens:
/// `open(p).map_err(…)?` is what `open` returns.
const RUST_UNWRAPS: [&str; 14] = [
    "unwrap",
    "expect",
    "unwrap_or_default",
    "unwrap_or_else",
    "clone",
    "to_owned",
    "map_err",
    "context",
    "with_context",
    "ok_or",
    "ok_or_else",
    "ok",
    "as_ref",
    "as_mut",
];

/// The type a Rust value has, when the code says it: a struct literal, a
/// variable or parameter declared with a type or bound to such a value, a
/// field of `self`, what a call returns. A closure parameter, a `for` or
/// `match` binding or an expression is `Unknown`: no method fits.
fn rust_value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
        return Receiver::Unknown;
    }
    match value.kind() {
        "identifier" => rust_variable(value, text(value, source), source, depth),
        "field_expression" => {
            let (Some(base), Some(field)) = (
                value.child_by_field_name("value"),
                value.child_by_field_name("field"),
            ) else {
                return Receiver::Unknown;
            };
            let base = if base.kind() == "self" {
                match rust_field(value, text(field, source), source) {
                    Receiver::Unknown => {
                        rust_impl_type(value, source).map_or(Receiver::Unknown, Receiver::Typed)
                    }
                    found => return found,
                }
            } else {
                rust_value(base, source, depth + 1)
            };
            match base {
                Receiver::Typed(_) | Receiver::Field(..) => {
                    Receiver::Field(Box::new(base), text(field, source).to_owned())
                }
                _ => Receiver::Unknown,
            }
        }
        "struct_expression" => value
            .child_by_field_name("name")
            .and_then(|n| rust_type(n, source))
            .map_or(Receiver::Unknown, |t| rust_own(value, t, source)),
        "call_expression" => {
            let unwrap = value
                .child_by_field_name("function")
                .filter(|f| f.kind() == "field_expression")
                .filter(|f| {
                    f.child_by_field_name("field")
                        .is_some_and(|m| RUST_UNWRAPS.contains(&text(m, source)))
                });
            match unwrap.and_then(|f| f.child_by_field_name("value")) {
                Some(inner) => rust_value(inner, source, depth + 1),
                None => result(value),
            }
        }
        "try_expression" | "parenthesized_expression" | "await_expression" => value
            .named_child(0)
            .map_or(Receiver::Unknown, |v| rust_value(v, source, depth + 1)),
        "reference_expression" => value
            .child_by_field_name("value")
            .map_or(Receiver::Unknown, |v| rust_value(v, source, depth + 1)),
        _ => Receiver::Unknown,
    }
}

/// The value of `x.f(` in a macro's tokens, `name` being `f`: the type of
/// variable `x` where the code declares it, else `None`.
pub(crate) fn rust_token_value<'t>(name: Node<'t>, source: &Code<'t>) -> Option<Receiver> {
    let dot = source.prev_sibling(name).filter(|d| d.kind() == ".")?;
    let var = source
        .prev_sibling(dot)
        .filter(|v| v.kind() == "identifier")?;
    if source.prev_sibling(var).is_some_and(|p| p.kind() == ".") {
        // `a.b.f(`: a field of a value, read no further.
        return None;
    }
    match rust_variable(var, var.utf8_text(source).ok()?, source, 0) {
        Receiver::Unknown => None,
        found => Some(found),
    }
}

/// The type of variable `name` where `at` reads it: the nearest `let`
/// before it in the blocks around it, else a parameter of the function.
fn rust_variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let binds = |pattern: Option<Node>| {
        pattern.is_some_and(|p| {
            let t = p.utf8_text(source).unwrap_or_default();
            t.strip_prefix("mut ").unwrap_or(t).trim() == name
        })
    };
    let mentions = |pattern: Option<Node>| {
        pattern.is_some_and(|p| {
            p.utf8_text(source)
                .unwrap_or_default()
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|w| w == name)
        })
    };
    let mut child = at;
    let mut scope = source.parent(at);
    while let Some(s) = scope {
        match s.kind() {
            "block" => {
                let mut cursor = s.walk();
                let last_let = s
                    .named_children(&mut cursor)
                    .filter(|c| c.end_byte() <= at.start_byte())
                    .filter(|c| c.kind() == "let_declaration")
                    .filter(|c| mentions(c.child_by_field_name("pattern")))
                    .last();
                if let Some(decl) = last_let {
                    if !binds(decl.child_by_field_name("pattern")) {
                        // Taken apart from a tuple or a struct.
                        return Receiver::Unknown;
                    }
                    if let Some(ty) = decl.child_by_field_name("type") {
                        return rust_type(ty, source)
                            .map_or(Receiver::Unknown, |t| rust_own(s, t, source));
                    }
                    return decl
                        .child_by_field_name("value")
                        .map_or(Receiver::Unknown, |v| rust_value(v, source, depth + 1));
                }
            }
            "function_item" => {
                let Some(params) = s.child_by_field_name("parameters") else {
                    return Receiver::Unknown;
                };
                let mut cursor = params.walk();
                let param = params
                    .named_children(&mut cursor)
                    .filter(|p| p.kind() == "parameter")
                    .find(|p| binds(p.child_by_field_name("pattern")));
                return param
                    .and_then(|p| p.child_by_field_name("type"))
                    .and_then(|t| rust_type(t, source))
                    .map_or(Receiver::Unknown, |t| rust_own(s, t, source));
            }
            // A closure's parameter has the type written with it, or one
            // the compiler infers.
            "closure_expression" => {
                let params = s.child_by_field_name("parameters");
                if mentions(params) {
                    let typed = params.and_then(|p| {
                        let mut cursor = p.walk();
                        p.named_children(&mut cursor)
                            .filter(|p| p.kind() == "parameter")
                            .find(|p| binds(p.child_by_field_name("pattern")))
                    });
                    return typed
                        .and_then(|p| p.child_by_field_name("type"))
                        .and_then(|t| rust_type(t, source))
                        .map_or(Receiver::Unknown, |t| rust_own(s, t, source));
                }
            }
            // `if let Some(x) = value` or `Ok(x)`: what the value holds,
            // since its type is read through `Option` and `Result`. The
            // body is a sibling of the condition, not inside it.
            "if_expression" | "while_expression" => {
                let condition = s.child_by_field_name("condition");
                if condition != Some(child)
                    && let Some(binding) = let_conditions(condition)
                        .into_iter()
                        .rev()
                        .find(|c| mentions(c.child_by_field_name("pattern")))
                {
                    return binding
                        .child_by_field_name("pattern")
                        .filter(|p| unwrapped_binding(*p, source) == Some(name))
                        .and_then(|_| binding.child_by_field_name("value"))
                        .map_or(Receiver::Unknown, |v| rust_value(v, source, depth + 1));
                }
            }
            // A binding the compiler types: a loop variable, a pattern of
            // `match`.
            "for_expression" | "match_arm" => {
                let pattern = s.child_by_field_name("pattern");
                if pattern != Some(child) && mentions(pattern) {
                    return Receiver::Unknown;
                }
            }
            _ => {}
        }
        child = s;
        scope = source.parent(s);
    }
    Receiver::Unknown
}

/// The `let` conditions of an `if` or `while` condition, in order: one, or
/// those of a chain `let a = x && let b = y`.
fn let_conditions(condition: Option<Node>) -> Vec<Node> {
    let Some(condition) = condition else {
        return vec![];
    };
    match condition.kind() {
        "let_condition" => vec![condition],
        "let_chain" => {
            let mut cursor = condition.walk();
            condition
                .named_children(&mut cursor)
                .filter(|c| c.kind() == "let_condition")
                .collect()
        }
        _ => vec![],
    }
}

/// `x` of the pattern `Some(x)`, `Ok(mut x)`, `Some(ref x)`.
fn unwrapped_binding<'t, 's>(pattern: Node<'t>, source: &'s Code<'t>) -> Option<&'s str> {
    if pattern.kind() != "tuple_struct_pattern" {
        return None;
    }
    let ty = pattern
        .child_by_field_name("type")?
        .utf8_text(source)
        .ok()?;
    if !matches!(ty, "Some" | "Ok") {
        return None;
    }
    let mut cursor = pattern.walk();
    let parts: Vec<Node> = pattern
        .named_children(&mut cursor)
        .filter(|n| n.kind() != "identifier" || n.utf8_text(source).ok() != Some(ty))
        .collect();
    let [part] = parts[..] else { return None };
    let text = part.utf8_text(source).ok()?;
    let text = text.strip_prefix("mut ").unwrap_or(text);
    let text = text.strip_prefix("ref ").unwrap_or(text).trim();
    text.chars()
        .all(|c| c.is_alphanumeric() || c == '_')
        .then_some(text)
}

/// Whether `name` read at `at` is a local of the function around it: a
/// `let` before it, a parameter, a closure parameter or a pattern binding.
fn rust_local<'t>(at: Node<'t>, name: &str, source: &Code<'t>) -> bool {
    let mentions = |pattern: Option<Node>| {
        pattern.is_some_and(|p| {
            p.utf8_text(source)
                .unwrap_or_default()
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|w| w == name)
        })
    };
    let mut scope = source.parent(at);
    while let Some(s) = scope {
        let found = match s.kind() {
            "block" => {
                let mut cursor = s.walk();
                s.named_children(&mut cursor).any(|c| {
                    c.kind() == "let_declaration"
                        && c.end_byte() <= at.start_byte()
                        && mentions(c.child_by_field_name("pattern"))
                })
            }
            "function_item" => return mentions(s.child_by_field_name("parameters")),
            "closure_expression" => mentions(s.child_by_field_name("parameters")),
            "for_expression" | "match_arm" | "let_condition" => {
                mentions(s.child_by_field_name("pattern"))
            }
            _ => false,
        };
        if found {
            return true;
        }
        scope = source.parent(s);
    }
    false
}

/// The declared type of field `name` of the type whose `impl` holds `at`,
/// when the same file declares that struct.
fn rust_field<'t>(at: Node<'t>, name: &str, source: &Code<'t>) -> Receiver {
    let Some(own) = rust_impl_type(at, source) else {
        return Receiver::Unknown;
    };
    let mut root = at;
    while let Some(p) = source.parent(root) {
        root = p;
    }
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if n.kind() == "struct_item"
            && n.child_by_field_name("name")
                .is_some_and(|m| text(m, source) == own)
        {
            let Some(body) = n.child_by_field_name("body") else {
                return Receiver::Unknown;
            };
            let mut cursor = body.walk();
            return body
                .named_children(&mut cursor)
                .filter(|f| f.kind() == "field_declaration")
                .find(|f| {
                    f.child_by_field_name("name")
                        .is_some_and(|m| text(m, source) == name)
                })
                .and_then(|f| f.child_by_field_name("type"))
                .and_then(|t| rust_type(t, source))
                .map_or(Receiver::Unknown, |t| rust_own(at, t, source));
        }
        if matches!(n.kind(), "source_file" | "declaration_list" | "mod_item") {
            let mut cursor = n.walk();
            stack.extend(n.named_children(&mut cursor));
        }
    }
    Receiver::Unknown
}

/// The fields of the structs a Rust file declares, at any module depth.
pub(crate) fn rust_fields<'t>(root: Node<'t>, source: &Code<'t>) -> Vec<Field> {
    let text = |n: Node| n.utf8_text(source).unwrap_or_default().to_owned();
    let mut out = vec![];
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "struct_item" => {
                let (Some(owner), Some(body)) =
                    (n.child_by_field_name("name"), n.child_by_field_name("body"))
                else {
                    continue;
                };
                let mut cursor = body.walk();
                for f in body.named_children(&mut cursor) {
                    let ty = f
                        .child_by_field_name("type")
                        .and_then(|t| rust_type(t, source));
                    if let (Some(name), Some(ty)) = (f.child_by_field_name("name"), ty) {
                        out.push(Field {
                            owner: text(owner),
                            name: text(name),
                            ty,
                        });
                    }
                }
            }
            "source_file" | "declaration_list" | "mod_item" => {
                let mut cursor = n.walk();
                stack.extend(n.named_children(&mut cursor));
            }
            _ => {}
        }
    }
    out.sort_by(|a, b| (&a.owner, &a.name).cmp(&(&b.owner, &b.name)));
    out
}

/// `Self` is the type of the `impl` around `at`.
fn rust_own<'t>(at: Node<'t>, ty: String, source: &Code<'t>) -> Receiver {
    if ty != "Self" {
        return Receiver::Typed(ty);
    }
    rust_impl_type(at, source).map_or(Receiver::Unknown, Receiver::Typed)
}

fn rust_impl_type<'t>(at: Node<'t>, source: &Code<'t>) -> Option<String> {
    let ty = ancestor(at, source, &["impl_item"])?.child_by_field_name("type")?;
    rust_type(ty, source).filter(|t| t != "Self")
}

/// The type a Rust type node names, through references and the wrappers a
/// call sees through: `Foo` of `&mut Foo`, `Box<Foo>`, `Result<Foo, E>`,
/// `crate::a::Foo<T>`. `None` for a standard library type, a primitive, a
/// tuple, a slice, a trait object or a generic parameter's bound.
fn rust_type<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    let text = |n: Node| n.utf8_text(source).unwrap_or_default().to_owned();
    loop {
        ty = match ty.kind() {
            "type_identifier" => return Some(text(ty)),
            "reference_type" => ty.child_by_field_name("type")?,
            "scoped_type_identifier" => {
                let path = text(ty.child_by_field_name("path")?);
                let root = path.split("::").next().unwrap_or_default();
                if matches!(root, "std" | "core" | "alloc") {
                    return None;
                }
                return Some(text(ty.child_by_field_name("name")?));
            }
            "generic_type" => {
                // The base is a name or a path, not a type with arguments:
                // one step.
                let name = rust_type(ty.child_by_field_name("type")?, source)?;
                if !RUST_WRAPPERS.contains(&name.as_str()) {
                    return Some(name);
                }
                ty.child_by_field_name("type_arguments")?.named_child(0)?
            }
            _ => return None,
        };
    }
}

// Ruby

const RUBY_METHODS: [&str; 2] = ["method", "singleton_method"];
const RUBY_CLASSES: [&str; 3] = ["class", "module", "singleton_class"];

/// `x.run`: `x = Foo.new` in the same method, and nothing else assigned to
/// it. `@x.run`: `@x = Foo.new` in the same class. `Foo.new.run`.
fn ruby<'t>(value: Node<'t>, source: &Code<'t>) -> Receiver {
    match value.kind() {
        "self" | "constant" | "scope_resolution" => Receiver::Unchecked,
        "identifier" => {
            let var = text(value, source);
            let Some(scope) = ancestor(value, source, &["method", "singleton_method", "program"])
            else {
                return Receiver::Unknown;
            };
            if ruby_parameter(scope, value, var, source) {
                return Receiver::Unknown;
            }
            let values = assigned(
                scope,
                &[&RUBY_METHODS[..], &RUBY_CLASSES[..]].concat(),
                |left| left.kind() == "identifier" && text(left, source) == var,
            );
            if values.is_empty() {
                // Not a local: a method of the class, called without parentheses.
                return ruby_own_method(value, var, source);
            }
            agreed(values.into_iter().map(|v| ruby_value(v, source)))
        }
        "instance_variable" => {
            let var = text(value, source);
            let Some(scope) = ancestor(value, source, &RUBY_CLASSES) else {
                return Receiver::Unknown;
            };
            ruby_field(scope, var, source)
        }
        "call" => ruby_value(value, source),
        _ => Receiver::Unknown,
    }
}

/// `Foo.new` is a `Foo`; another call is what its method returns.
fn ruby_value<'t>(value: Node<'t>, source: &Code<'t>) -> Receiver {
    match ruby_new(value, source) {
        Receiver::Unknown if value.kind() == "call" => result(value),
        found => found,
    }
}

/// The type of field `@var` of the class `class`: what every assignment to
/// it in the class makes with `Foo.new`.
fn ruby_field<'t>(class: Node<'t>, var: &str, source: &Code<'t>) -> Receiver {
    let values = assigned(class, &RUBY_CLASSES, |left| {
        left.kind() == "instance_variable" && text(left, source) == var
    });
    agreed(values.into_iter().map(|v| ruby_new(v, source)))
}

/// `name` called bare in a class: the method of that name in the same class
/// body, or its `attr_reader`, typed by what it returns.
fn ruby_own_method<'t>(at: Node<'t>, name: &str, source: &Code<'t>) -> Receiver {
    let Some(class) = ancestor(at, source, &RUBY_CLASSES) else {
        return Receiver::Unknown;
    };
    let Some(body) = class.child_by_field_name("body") else {
        return Receiver::Unknown;
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "method"
                if member
                    .child_by_field_name("name")
                    .is_some_and(|n| text(n, source) == name) =>
            {
                return ruby_returns(member, source).map_or(Receiver::Unknown, Receiver::Typed);
            }
            "call"
                if member.child_by_field_name("method").is_some_and(|m| {
                    matches!(text(m, source), "attr_reader" | "attr_accessor")
                }) =>
            {
                let Some(args) = member.child_by_field_name("arguments") else {
                    continue;
                };
                let mut inner = args.walk();
                let names_it = args
                    .named_children(&mut inner)
                    .any(|a| a.kind() == "simple_symbol" && text(a, source) == format!(":{name}"));
                if names_it {
                    return ruby_field(class, &format!("@{name}"), source);
                }
            }
            _ => {}
        }
    }
    Receiver::Unknown
}

/// What a Ruby method returns, when its body says it for sure: it ends with
/// `Foo.new`, or with a local or a field that only `Foo.new` is assigned to,
/// and has no `return` elsewhere.
fn ruby_returns<'t>(method: Node<'t>, source: &Code<'t>) -> Option<String> {
    let body = method.child_by_field_name("body")?;
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        if n.kind() == "return" {
            return None;
        }
        if n != body && RUBY_METHODS.contains(&n.kind()) {
            continue;
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    let last = if body.kind() == "body_statement" {
        last(body)?
    } else {
        body
    };
    let found = match last.kind() {
        "call" => ruby_new(last, source),
        "instance_variable" => {
            let var = last.utf8_text(source).unwrap_or_default();
            ruby_field(ancestor(method, source, &RUBY_CLASSES)?, var, source)
        }
        "identifier" => {
            let var = last.utf8_text(source).unwrap_or_default();
            let values = assigned(method, &RUBY_CLASSES, |left| {
                left.kind() == "identifier" && left.utf8_text(source).ok() == Some(var)
            });
            agreed(values.into_iter().map(|v| ruby_new(v, source)))
        }
        _ => Receiver::Unknown,
    };
    match found {
        Receiver::Typed(ty) => Some(ty),
        _ => None,
    }
}

/// Whether `var` is a parameter of the method `scope` or of a block that
/// holds `at`.
fn ruby_parameter<'t>(scope: Node<'t>, at: Node<'t>, var: &str, source: &Code<'t>) -> bool {
    let lists = |n: Node| -> bool {
        let mut cursor = n.walk();
        n.named_children(&mut cursor)
            .filter(|c| {
                matches!(
                    c.kind(),
                    "method_parameters" | "block_parameters" | "lambda_parameters"
                )
            })
            .any(|params| {
                let mut stack = vec![params];
                while let Some(p) = stack.pop() {
                    if p.kind() == "identifier" && text(p, source) == var {
                        return true;
                    }
                    let mut inner = p.walk();
                    stack.extend(p.named_children(&mut inner));
                }
                false
            })
    };
    let mut node = source.parent(at);
    while let Some(n) = node {
        if lists(n) {
            return true;
        }
        if n == scope {
            return false;
        }
        node = source.parent(n);
    }
    false
}

/// `Foo.new(…)` or `A::Foo.new`: a `Foo`.
fn ruby_new<'t>(node: Node<'t>, source: &Code<'t>) -> Receiver {
    if node.kind() != "call"
        || node
            .child_by_field_name("method")
            .and_then(|m| m.utf8_text(source).ok())
            != Some("new")
    {
        return Receiver::Unknown;
    }
    let class = node
        .child_by_field_name("receiver")
        .and_then(|r| match r.kind() {
            "constant" => Some(text(r, source).to_owned()),
            "scope_resolution" => {
                let name = text(r.child_by_field_name("name")?, source);
                Some(match r.child_by_field_name("scope") {
                    Some(scope) => qualified(text(scope, source), name),
                    None => name.to_owned(),
                })
            }
            _ => None,
        });
    class.map_or(Receiver::Unknown, Receiver::Typed)
}

// Shared

/// The values assigned in `scope` to what `left` accepts, not looking into
/// the nested scopes `stop` names.
fn assigned<'t>(scope: Node<'t>, stop: &[&str], left: impl Fn(Node<'t>) -> bool) -> Vec<Node<'t>> {
    let mut found = vec![];
    let mut stack = vec![];
    let mut cursor = scope.walk();
    stack.extend(scope.named_children(&mut cursor));
    while let Some(n) = stack.pop() {
        if stop.contains(&n.kind()) {
            continue;
        }
        if matches!(
            n.kind(),
            "assignment" | "operator_assignment" | "assignment_expression"
        ) && n.child_by_field_name("left").is_some_and(&left)
            && let Some(right) = n.child_by_field_name("right")
        {
            found.push(right);
        }
        let mut inner = n.walk();
        stack.extend(n.named_children(&mut inner));
    }
    found
}

/// One type when every value agrees on it; `Unknown` otherwise, and when
/// there is no value.
fn agreed(values: impl Iterator<Item = Receiver>) -> Receiver {
    let mut seen: Option<Receiver> = None;
    for v in values {
        match (&seen, &v) {
            (_, Receiver::Unknown | Receiver::Unchecked) => return Receiver::Unknown,
            (Some(s), v) if s != v => return Receiver::Unknown,
            _ => seen = Some(v),
        }
    }
    seen.unwrap_or(Receiver::Unknown)
}

fn ancestor<'t>(node: Node<'t>, source: &Code<'t>, kinds: &[&str]) -> Option<Node<'t>> {
    let mut at = source.parent(node);
    while let Some(n) = at {
        if kinds.contains(&n.kind()) {
            return Some(n);
        }
        at = source.parent(n);
    }
    None
}

fn last(node: Node) -> Option<Node> {
    let count = node.named_child_count().checked_sub(1)?;
    node.named_child(u32::try_from(count).ok()?)
}

/// `Sinatra::Request` of `Sinatra::Request` or `app.Sinatra.Request`: the
/// type and the one name it sits in.
fn qualified(scope: &str, name: &str) -> String {
    let scope = scope
        .rsplit(['.', ':'])
        .find(|s| !s.is_empty())
        .unwrap_or(scope);
    format!("{scope}::{name}")
}

/// What the call at `call` returns: settled once the file's calls are read.
fn result(call: Node) -> Receiver {
    Receiver::Pending(call.start_byte(), call.end_byte())
}

/// The type a method or function says it returns, and for a C# extension
/// method the type it extends (`this Foo x`). A PHP `self` or `static` is
/// returned as written: the caller knows the class.
pub(crate) fn signature<'t>(
    lang: Lang,
    def: Node<'t>,
    source: &Code<'t>,
) -> (Option<String>, Option<String>) {
    let returns = match (lang, def.kind()) {
        (Lang::Java, "method_declaration") => {
            type_name(lang, def.child_by_field_name("type"), source)
        }
        (Lang::CSharp, "method_declaration") => {
            type_name(lang, def.child_by_field_name("returns"), source)
        }
        (Lang::Php, "method_declaration" | "function_definition") => {
            let ty = def.child_by_field_name("return_type");
            match ty.map(|t| text(t, source).trim_start_matches('?')) {
                Some(own @ ("self" | "static")) => Some(own.to_owned()),
                _ => type_name(lang, ty, source),
            }
        }
        (Lang::Ruby, "method" | "singleton_method") => ruby_returns(def, source),
        // `Self` is returned as `self`: the caller knows the type.
        (Lang::Rust, "function_item") => def
            .child_by_field_name("return_type")
            .and_then(|t| rust_type(t, source))
            .map(|t| if t == "Self" { "self".to_owned() } else { t }),
        (Lang::Python, _) => python::returns(def, source),
        (Lang::Go, _) => go::returns(def, source),
        (Lang::TypeScript | Lang::Tsx | Lang::JavaScript, _) => typescript::returns(def, source),
        (Lang::Kotlin, _) => kotlin::returns(def, source),
        (Lang::Dart, _) => dart::returns(def, source),
        (Lang::Swift, _) => swift::returns(def, source),
        (Lang::Scala, _) => scala::returns(def, source),
        (Lang::Groovy, _) => groovy::returns(def, source),
        (Lang::Zig, _) => zig::returns(def, source),
        _ => None,
    };
    let extends = (lang == Lang::CSharp && def.kind() == "method_declaration")
        .then(|| {
            let params = def.child_by_field_name("parameters")?;
            let mut cursor = params.walk();
            let first = params
                .named_children(&mut cursor)
                .find(|p| p.kind() == "parameter")?;
            let mut inner = first.walk();
            let this = first
                .named_children(&mut inner)
                .any(|m| m.kind() == "modifier" && text(m, source) == "this");
            let ty = type_name(lang, first.child_by_field_name("type"), source)?;
            this.then(|| ty.rsplit("::").next().unwrap_or(&ty).to_owned())
        })
        .flatten()
        .or_else(|| match lang {
            Lang::Kotlin => kotlin::extends(def, source),
            Lang::Scala => scala::extends(def, source),
            _ => None,
        });
    (returns, extends)
}
