//! TypeScript and JavaScript: a value's type from its annotation (`x: Foo`,
//! `-> Foo`) or its `JSDoc` (`@param {Foo} x`, `@type {Foo}`, `@returns
//! {Foo}`), from `new Foo()` or `as Foo`, and of `this.x` from the class's
//! field, constructor parameter or what its methods assign to it.

use tree_sitter::Node;

use super::{MAX_DEPTH, MAX_NESTING, agreed, ancestor, result};
use crate::extract::{Code, Receiver, text, typed};

const FUNCTIONS: [&str; 6] = [
    "function_declaration",
    "function_expression",
    "generator_function_declaration",
    "generator_function",
    "arrow_function",
    "method_definition",
];

const CLASSES: [&str; 3] = ["class_declaration", "abstract_class_declaration", "class"];

/// The type of the value `value` where it is written.
pub(super) fn value<'t>(value: Node<'t>, source: &Code<'t>, depth: u8) -> Receiver {
    if depth > MAX_DEPTH {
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
        // `const fmt = require('./format')`: a module, as an import binds it.
        "call_expression"
            if value
                .child_by_field_name("function")
                .is_some_and(|f| f.kind() == "identifier" && text(f, source) == "require") =>
        {
            Receiver::Unchecked
        }
        "call_expression" => result(value),
        "as_expression" => {
            let count = value.named_child_count();
            let ty = count
                .checked_sub(1)
                .and_then(|i| u32::try_from(i).ok())
                .and_then(|i| value.named_child(i));
            typed(ty, source, type_name)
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
fn parent<'t>(at: Node<'t>, source: &Code<'t>) -> Receiver {
    let Some(class) = ancestor(at, source, &CLASSES) else {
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
fn variable<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let mut child = at;
    let mut scope = source.parent(at);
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
        scope = source.parent(s);
    }
    Receiver::Unchecked
}

/// The type a parameter of `function` named `name` is annotated with.
fn parameter<'t>(function: Node<'t>, name: &str, source: &Code<'t>) -> Option<Receiver> {
    // `x => x.run()`: one parameter, without parentheses or a type.
    if let Some(p) = function.child_by_field_name("parameter") {
        return mentions(p, name, source).then_some(Receiver::Unknown);
    }
    let params = function.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        // JavaScript writes a parameter bare, or `x = 1`.
        let pattern = match p.kind() {
            "identifier" => Some(p),
            "assignment_pattern" => p.child_by_field_name("left"),
            _ => p.child_by_field_name("pattern"),
        };
        let Some(pattern) = pattern else {
            if mentions(p, name, source) {
                return Some(Receiver::Unknown);
            }
            continue;
        };
        if pattern.kind() == "identifier" && text(pattern, source) == name {
            return Some(match p.child_by_field_name("type") {
                Some(ty) => typed(Some(ty), source, type_name),
                None => documented(function, &["param", "arg", "argument"], Some(name), source),
            });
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
fn declares<'t>(node: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Option<Receiver> {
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
                        return Some(typed(Some(ty), source, type_name));
                    }
                    if let Some(ty) = jsdoc(node, source).and_then(|doc| tag(doc, &["type"], None))
                    {
                        return Some(jsdoc_typed(&ty));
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

fn mentions<'t>(node: Node<'t>, name: &str, source: &Code<'t>) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if matches!(
            n.kind(),
            "identifier" | "shorthand_property_identifier_pattern"
        ) {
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

/// The type of `this.name` in the class around `at`: its field, or a
/// constructor parameter that declares it (`private repo: Repo`).
fn field<'t>(at: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let Some(body) = ancestor(at, source, &CLASSES).and_then(|c| c.child_by_field_name("body"))
    else {
        return Receiver::Unknown;
    };
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        match member.kind() {
            "public_field_definition" | "field_definition"
                if member
                    .child_by_field_name("name")
                    .or_else(|| member.child_by_field_name("property"))
                    .is_some_and(|n| text(n, source) == name) =>
            {
                if let Some(ty) = member.child_by_field_name("type") {
                    return typed(Some(ty), source, type_name);
                }
                if let Some(ty) = jsdoc(member, source).and_then(|doc| tag(doc, &["type"], None)) {
                    return jsdoc_typed(&ty);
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
                        return typed(p.child_by_field_name("type"), source, type_name);
                    }
                }
            }
            _ => {}
        }
    }
    assigned_field(body, name, source, depth)
}

/// The type of `this.name` from what the class's methods assign to it, as
/// JavaScript declares a field: a `@type` on an assignment decides, else
/// every value assigned, `null` and `undefined` aside, must agree.
fn assigned_field<'t>(body: Node<'t>, name: &str, source: &Code<'t>, depth: u8) -> Receiver {
    let mut values = vec![];
    let mut stack = vec![body];
    while let Some(n) = stack.pop() {
        if n.kind() == "assignment_expression"
            && let Some(left) = n.child_by_field_name("left")
            && left.kind() == "member_expression"
            && left
                .child_by_field_name("object")
                .is_some_and(|o| o.kind() == "this")
            && left
                .child_by_field_name("property")
                .is_some_and(|p| text(p, source) == name)
        {
            let statement = source
                .parent(n)
                .filter(|p| p.kind() == "expression_statement");
            if let Some(ty) = statement
                .and_then(|s| jsdoc(s, source))
                .and_then(|doc| tag(doc, &["type"], None))
            {
                return jsdoc_typed(&ty);
            }
            if let Some(v) = n.child_by_field_name("right")
                && !matches!(v.kind(), "null" | "undefined")
            {
                values.push(v);
            }
        }
        // A class inside has its own `this`.
        if n != body && CLASSES.contains(&n.kind()) {
            continue;
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    if values.is_empty() {
        return Receiver::Unknown;
    }
    agreed(values.into_iter().map(|v| value(v, source, depth + 1)))
}

/// The `/** … */` comment right before `node`, or before the statement
/// that declares it: `export`, `const f = function`, `x.y = function`.
fn jsdoc<'t, 's>(node: Node<'t>, source: &'s Code<'t>) -> Option<&'s str> {
    let mut at = node;
    loop {
        if let Some(comment) = source
            .prev_named_sibling(at)
            .filter(|c| c.kind() == "comment")
        {
            let doc = text(comment, source);
            return doc.starts_with("/**").then_some(doc);
        }
        match source.parent(at) {
            Some(p)
                if matches!(
                    p.kind(),
                    "export_statement"
                        | "variable_declarator"
                        | "lexical_declaration"
                        | "variable_declaration"
                        | "assignment_expression"
                        | "expression_statement"
                ) =>
            {
                at = p;
            }
            _ => return None,
        }
    }
}

/// The type a `JSDoc` block gives with one of `tags`: `@param {Foo} name`
/// for the parameter `name`, `@type {Foo}`, `@returns {Foo}`.
fn tag(doc: &str, tags: &[&str], name: Option<&str>) -> Option<String> {
    let mut rest = doc;
    while let Some(at) = rest.find('@') {
        rest = &rest[at + 1..];
        let word_end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        if !tags.contains(&&rest[..word_end]) {
            continue;
        }
        let after = rest[word_end..].trim_start();
        let Some(body) = after.strip_prefix('{') else {
            continue;
        };
        let mut depth = 1;
        let close = body.char_indices().find_map(|(i, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        })?;
        let ty = &body[..close];
        let Some(name) = name else {
            return Some(ty.to_owned());
        };
        let named = body[close + 1..]
            .trim_start()
            .trim_start_matches('[')
            .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
            .next();
        if named == Some(name) {
            return Some(ty.to_owned());
        }
    }
    None
}

/// What a function's `JSDoc` gives with one of `tags`.
fn documented<'t>(
    function: Node<'t>,
    tags: &[&str],
    name: Option<&str>,
    source: &Code<'t>,
) -> Receiver {
    jsdoc(function, source)
        .and_then(|doc| tag(doc, tags, name))
        .map_or(Receiver::Unknown, |ty| jsdoc_typed(&ty))
}

fn jsdoc_typed(ty: &str) -> Receiver {
    jsdoc_type(ty).map_or(Receiver::Unknown, Receiver::Typed)
}

/// The class a `JSDoc` type names: `Foo`, `?Foo`, `Foo|null`, `Promise<Foo>`,
/// `import('./x').Foo`, `module:x~Foo`. `None` for a built-in, a union of
/// classes, an array or a record; nothing either for a type nested deeper
/// than `MAX_NESTING`, as each step reads the whole text again.
fn jsdoc_type(ty: &str) -> Option<String> {
    let mut ty = ty;
    for _ in 0..=MAX_NESTING {
        ty = ty
            .trim()
            .trim_start_matches(['?', '!'])
            .trim_end_matches('=');
        let parts: Vec<&str> = split_union(ty)
            .into_iter()
            .map(str::trim)
            .filter(|p| !matches!(*p, "null" | "undefined" | "void"))
            .collect();
        let [one] = parts[..] else { return None };
        if one.len() != ty.len() {
            ty = one;
            continue;
        }
        if let Some(inner) = one
            .strip_prefix("Promise<")
            .and_then(|r| r.strip_suffix('>'))
        {
            ty = inner;
            continue;
        }
        let base = one.split('<').next().unwrap_or(one);
        if base.contains(['[', '(', '{', '*']) && !base.starts_with("import(") {
            return None;
        }
        let last = base
            .rsplit(['.', '~', '#', ':', ')'])
            .next()
            .unwrap_or(base)
            .trim();
        return (last.starts_with(char::is_uppercase)
            && last
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '$'))
        .then(|| last.to_owned());
    }
    None
}

/// `A|B<C|D>` → `A`, `B<C|D>`.
fn split_union(ty: &str) -> Vec<&str> {
    let mut parts = vec![];
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in ty.char_indices() {
        match c {
            '<' | '(' | '{' | '[' => depth += 1,
            '>' | ')' | '}' | ']' => depth -= 1,
            '|' if depth == 0 => {
                parts.push(&ty[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&ty[start..]);
    parts
}

/// The class or interface a type names: `Foo` of `Foo`, `ns.Foo`,
/// `Foo<T>`, `Foo | undefined`, `Promise<Foo>`; `self` for `this`. `None`
/// for a built-in type, a literal, an array or a union of types.
fn type_name<'t>(mut ty: Node<'t>, source: &Code<'t>) -> Option<String> {
    loop {
        ty = match ty.kind() {
            "type_annotation" | "parenthesized_type" => ty.named_child(0)?,
            "type_identifier" => return Some(text(ty, source).to_owned()),
            "nested_type_identifier" => ty.child_by_field_name("name")?,
            "this_type" => return Some("self".to_owned()),
            "generic_type" => {
                // The name is a name or a path, not a type with arguments:
                // one step.
                let name = type_name(ty.child_by_field_name("name")?, source)?;
                if name != "Promise" {
                    return Some(name);
                }
                ty.child_by_field_name("type_arguments")?.named_child(0)?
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
                        ("literal_type" | "predefined_type", "undefined")
                            | ("literal_type", "null")
                    ) {
                        members.push(m);
                    }
                }
                let [one] = members[..] else { return None };
                one
            }
            _ => return None,
        };
    }
}

/// What a function or method says it returns; of a variable, what the
/// function it holds says.
pub(super) fn returns<'t>(def: Node<'t>, source: &Code<'t>) -> Option<String> {
    let function = if def.kind() == "variable_declarator" {
        def.child_by_field_name("value")?
    } else {
        def
    };
    match function.child_by_field_name("return_type") {
        Some(ty) => type_name(ty, source),
        None => jsdoc(def, source)
            .and_then(|doc| tag(doc, &["returns", "return"], None))
            .and_then(|ty| jsdoc_type(&ty)),
    }
}
