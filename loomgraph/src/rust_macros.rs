//! Functions that a `macro_rules!` macro of the tree writes, such as the
//! tests of `rgtest!(name, |dir: Dir, cmd: TestCommand| { … })`. The
//! compiler sees a function `name` whose body runs the closure; the graph
//! gets the same: a node at the invocation, and the calls in the other
//! arguments, read as Rust code, from that node.

use serde::{Deserialize, Serialize};
use tree_sitter::Node;

use crate::extract::{Call, FileFacts, Receiver};

/// A macro that writes `fn $x` where `$x:ident` is its argument number
/// `arg`, counting from 0 by top-level commas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FnMacro {
    pub name: String,
    pub arg: usize,
}

/// A macro invoked where an item goes, `name!(…);` at the top of a file or
/// a module.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroItem {
    pub name: String,
    /// The bytes of its arguments, delimiters included.
    pub start: usize,
    pub end: usize,
    /// The inline modules it sits in, outermost first.
    pub owners: Vec<String>,
}

/// The macros `root` defines that write a function named by an argument,
/// and the macros it invokes as items. Inline modules are entered with a
/// stack, not recursion: a file can nest deeper than the stack goes.
pub(crate) fn scan(root: Node, source: &[u8]) -> (Vec<FnMacro>, Vec<MacroItem>) {
    let mut defined = vec![];
    let mut items = vec![];
    let text = |n: Node| n.utf8_text(source).unwrap_or_default().to_owned();
    // A level for each module entered, below the file's own.
    let mut owners: Vec<String> = vec![];
    let mut levels = vec![children(root)];
    while let Some(level) = levels.last_mut() {
        let Some(child) = level.next() else {
            levels.pop();
            if !levels.is_empty() {
                owners.pop();
            }
            continue;
        };
        // At the top of a file the grammar reads `name!(…);` as a
        // statement.
        let child = match child.named_child(0) {
            Some(inner) if child.kind() == "expression_statement" => inner,
            _ => child,
        };
        match child.kind() {
            "macro_definition" => {
                // Every rule must write the function from the same
                // argument: which rule an invocation takes is the
                // compiler's to match.
                let mut rules = child.walk();
                let args: Vec<Option<usize>> = child
                    .named_children(&mut rules)
                    .filter(|r| r.kind() == "macro_rule")
                    .map(|r| fn_argument(r, source))
                    .collect();
                if let (Some(name), Some(Some(arg))) =
                    (child.child_by_field_name("name"), args.first())
                    && args.iter().all(|a| a == &Some(*arg))
                {
                    defined.push(FnMacro {
                        name: text(name),
                        arg: *arg,
                    });
                }
            }
            "macro_invocation" => {
                let name = child.child_by_field_name("macro");
                let args = child
                    .named_children(&mut child.walk())
                    .find(|n| n.kind() == "token_tree");
                if let (Some(name), Some(args)) = (name, args)
                    && name.kind() == "identifier"
                {
                    items.push(MacroItem {
                        name: text(name),
                        start: args.start_byte(),
                        end: args.end_byte(),
                        owners: owners.clone(),
                    });
                }
            }
            "mod_item" => {
                if let (Some(name), Some(body)) = (
                    child.child_by_field_name("name"),
                    child.child_by_field_name("body"),
                ) {
                    owners.push(text(name));
                    levels.push(children(body));
                }
            }
            _ => {}
        }
    }
    (defined, items)
}

fn children(node: Node<'_>) -> std::vec::IntoIter<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .collect::<Vec<_>>()
        .into_iter()
}

/// The argument of a `macro_rule` that names a function its expansion
/// defines: `$name:ident` on the left, `fn $name` on the right.
fn fn_argument(rule: Node, source: &[u8]) -> Option<usize> {
    let left = rule.child_by_field_name("left")?;
    let right = rule.child_by_field_name("right")?;
    let mut arg = 0;
    let mut cursor = left.walk();
    for part in left.children(&mut cursor) {
        match part.kind() {
            "," => arg += 1,
            "token_binding_pattern" => {
                let name = part.child_by_field_name("name")?;
                let kind = part.child_by_field_name("type")?;
                if kind.utf8_text(source).ok()? == "ident"
                    && writes_fn(right, name.utf8_text(source).ok()?, source)
                {
                    return Some(arg);
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether `fn $var` appears in the token tree `tree`, at any depth.
fn writes_fn(tree: Node, var: &str, source: &[u8]) -> bool {
    let mut trees = vec![tree];
    while let Some(tree) = trees.pop() {
        let mut cursor = tree.walk();
        let children: Vec<Node> = tree.children(&mut cursor).collect();
        if children.windows(2).any(|pair| {
            pair[0].kind() == "fn"
                && pair[1].kind() == "metavariable"
                && pair[1].utf8_text(source).is_ok_and(|t| t == var)
        }) {
            return true;
        }
        trees.extend(children.into_iter().filter(|c| c.kind() == "token_tree"));
    }
    false
}

/// The facts of the function that invocation `item` of a macro that names
/// it by argument `arg` writes, read from `source`, the whole file: the
/// function, at the line of its name, and the calls of the other
/// arguments, at their lines. Nothing when `item`'s offsets do not fit
/// `source`: the file was saved again since it was parsed.
#[must_use]
pub fn expand(source: &str, item: &MacroItem, arg: usize) -> Option<FileFacts> {
    let args = source.get(item.start + 1..item.end.checked_sub(1)?)?;
    let parts = split_top(args);
    let (at, name) = parts.get(arg).copied()?;
    let name_trimmed = name.trim();
    if name_trimmed.is_empty()
        || !name_trimmed
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_')
    {
        return None;
    }
    let name_at = item.start + 1 + at + (name.len() - name.trim_start().len());
    // The other arguments keep their lines: the name gives way to `()`, so
    // they stay a tuple with as many parts.
    let mut body = String::with_capacity(args.len() + 2);
    body.push('(');
    body.push_str(&args[..at]);
    body.push_str("()");
    body.push_str(&args[at + name.len()..]);
    body.push(')');
    let open_row = source.get(..item.start)?.matches('\n').count();
    let name_row = source.get(..name_at)?.matches('\n').count();
    let code = format!(
        "{}fn {name_trimmed}() {{ let _ = {body}; }}",
        "\n".repeat(open_row)
    );
    let mut facts = crate::extract::extract(crate::lang::Lang::Rust, &code);
    let first = facts.defs.first_mut()?;
    first.line = u32::try_from(name_row + 1).unwrap_or(u32::MAX);
    for def in &mut facts.defs {
        let mut owners = item.owners.clone();
        owners.append(&mut def.owners);
        def.owners = owners;
    }
    let nesting = u32::try_from(item.owners.len()).unwrap_or(u32::MAX);
    for call in facts.calls.iter_mut().chain(&mut facts.reads) {
        call.nesting += nesting;
    }
    Some(facts)
}

/// The lines of `item`'s arguments, 1-based.
#[must_use]
pub fn lines(source: &str, item: &MacroItem) -> std::ops::RangeInclusive<u32> {
    let row = |at: usize| {
        let n = source.get(..at).map_or(0, |s| s.matches('\n').count());
        u32::try_from(n + 1).unwrap_or(u32::MAX)
    };
    row(item.start)..=row(item.end)
}

/// `a, (b, c), d` → its top-level parts with their byte offsets.
fn split_top(text: &str) -> Vec<(usize, &str)> {
    let mut parts = vec![];
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in text.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push((start, &text[start..i]));
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push((start, &text[start..]));
    parts
}

impl FileFacts {
    /// Adds `other`, the facts of more code of the same file.
    pub fn absorb(&mut self, other: FileFacts) {
        let offset = self.defs.len();
        let shift = |call: &mut Call| shift_call(call, offset);
        let mut calls = other.calls;
        let mut reads = other.reads;
        calls.iter_mut().for_each(shift);
        reads.iter_mut().for_each(shift);
        self.defs.extend(other.defs);
        self.calls.extend(calls);
        self.reads.extend(reads);
        self.relations.extend(other.relations);
        self.fields.extend(other.fields);
    }
}

fn shift_call(call: &mut Call, offset: usize) {
    call.from = call.from.map(|d| d + offset);
    let mut at = &mut call.receiver;
    loop {
        match at {
            Receiver::Result(inner) => {
                inner.from = inner.from.map(|d| d + offset);
                at = &mut inner.receiver;
            }
            Receiver::Field(base, _) => at = base,
            _ => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use tree_sitter::Parser;

    use super::{FnMacro, MacroItem, expand, scan};

    /// The file can change between the parse and the expansion: offsets
    /// from the parse may then fall inside a character.
    #[test]
    fn offsets_off_a_character_boundary_expand_to_nothing() {
        let item = |start, end| MacroItem {
            name: "check".to_owned(),
            start,
            end,
            owners: vec![],
        };
        let source = "éa, b)";
        assert!(expand(source, &item(1, source.len()), 0).is_none());
        assert!(expand(source, &item(40, 50), 0).is_none());
    }

    #[test]
    fn a_macro_that_writes_a_function_is_found_with_its_invocations() {
        let code = "macro_rules! pick {\n    (not, $name:ident) => { pick!($name); };\n    ($name:ident) => { fn $name() {} };\n}\nmacro_rules! check {\n    ($name:ident, $fun:expr) => {\n        #[test]\n        fn $name() { $fun(1); }\n    };\n}\n\ncheck!(bumps, |c: u32| { c.bump(); });\nmod inner {\n    check!(other, |c: u32| c);\n}\n";
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .expect("the grammar loads");
        let tree = parser.parse(code, None).expect("the code parses");
        let (defined, items) = scan(tree.root_node(), code.as_bytes());
        assert_eq!(
            defined,
            [FnMacro {
                name: "check".to_owned(),
                arg: 0
            }],
            "{}",
            tree.root_node().to_sexp()
        );
        let found: Vec<(&str, &[String])> = items
            .iter()
            .map(|i| (i.name.as_str(), i.owners.as_slice()))
            .collect();
        assert_eq!(
            found,
            [("check", &[][..]), ("check", &["inner".to_owned()][..])]
        );
    }
}
