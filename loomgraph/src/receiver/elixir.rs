//! Elixir: a call names its module (`Strings.trim()`, `__MODULE__.stop()`)
//! or none, so only a call through a variable (`x.foo()`) has no known
//! target. The head of a `def` and anything inside a module attribute
//! (`@spec run(list)`) look like calls but are not.

use tree_sitter::Node;

use crate::extract::Receiver;

const DEFINES: [&str; 7] = [
    "def",
    "defp",
    "defmacro",
    "defmacrop",
    "defguard",
    "defguardp",
    "defdelegate",
];

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

pub(super) fn of(call: Node, source: &[u8]) -> Receiver {
    if head(call, source) || in_attribute(call) {
        return Receiver::Unknown;
    }
    let target = (call.kind() == "call")
        .then(|| call.child_by_field_name("target"))
        .flatten();
    let Some(dot) = target.filter(|t| t.kind() == "dot") else {
        return Receiver::Unchecked;
    };
    match dot.child_by_field_name("left") {
        Some(left) if left.kind() == "alias" => Receiver::Unchecked,
        Some(left) if left.kind() == "identifier" && text(left, source) == "__MODULE__" => {
            Receiver::Unchecked
        }
        _ => Receiver::Unknown,
    }
}

/// Whether `call` is the head of a definition: `run(items)` of
/// `def run(items) do`, also before a `when` guard.
fn head(call: Node, source: &[u8]) -> bool {
    let mut node = call;
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "binary_operator"
                if parent
                    .child_by_field_name("operator")
                    .is_some_and(|o| o.kind() == "when")
                    && parent.child_by_field_name("left") == Some(node) =>
            {
                node = parent;
            }
            "arguments" => {
                return parent.named_child(0) == Some(node)
                    && parent
                        .parent()
                        .and_then(|def| def.child_by_field_name("target"))
                        .is_some_and(|t| DEFINES.contains(&text(t, source)));
            }
            _ => return false,
        }
    }
    false
}

/// Whether `call` sits in a module attribute: a typespec, a doc, a value
/// computed when the module compiles.
fn in_attribute(call: Node) -> bool {
    let mut node = call;
    while let Some(parent) = node.parent() {
        if parent.kind() == "unary_operator"
            && parent
                .child_by_field_name("operator")
                .is_some_and(|o| o.kind() == "@")
        {
            return true;
        }
        if parent.kind() == "do_block" {
            return false;
        }
        node = parent;
    }
    false
}
