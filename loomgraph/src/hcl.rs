//! Terraform: each block is named the way an expression refers to it
//! (`aws_instance.web`, `data.aws_ami.ubuntu`, `var.region`,
//! `local.name`, `module.network`, `output.ip`), and each such reference
//! in an expression is a read. A `module` block's local `source` is
//! imported. A name is built from several labels, which a query can't
//! join, so the whole file is read here.

use tree_sitter::Node;

use crate::extract::{Call, Def, DefKind, FileFacts, Import, Receiver, line_of};

fn text<'s>(n: Node, source: &'s [u8]) -> &'s str {
    n.utf8_text(source).unwrap_or_default()
}

pub(crate) fn facts(root: Node, source: &[u8], out: &mut FileFacts) {
    // A license header is a comment before the body.
    let mut cursor = root.walk();
    let Some(body) = root
        .named_children(&mut cursor)
        .find(|b| b.kind() == "body")
    else {
        return;
    };
    let mut cursor = body.walk();
    for block in body
        .named_children(&mut cursor)
        .filter(|b| b.kind() == "block")
    {
        let Some(kind) = block.named_child(0).map(|k| text(k, source)) else {
            continue;
        };
        let labels = labels(block, source);
        if kind == "locals" {
            let Some(inner) = block_body(block) else {
                continue;
            };
            let mut cursor = inner.walk();
            for attr in inner
                .named_children(&mut cursor)
                .filter(|a| a.kind() == "attribute")
            {
                let Some(name) = attr.named_child(0) else {
                    continue;
                };
                let at = push(
                    out,
                    format!("local.{}", text(name, source)),
                    DefKind::Constant,
                    attr,
                );
                references(attr, source, Some(at), out);
            }
            continue;
        }
        let named = match (kind, labels.as_slice()) {
            ("resource", [ty, name]) => Some((format!("{ty}.{name}"), DefKind::Resource)),
            ("data", [ty, name]) => Some((format!("data.{ty}.{name}"), DefKind::Resource)),
            ("module", [name]) => Some((format!("module.{name}"), DefKind::Module)),
            ("variable", [name]) => Some((format!("var.{name}"), DefKind::Constant)),
            ("output", [name]) => Some((format!("output.{name}"), DefKind::Constant)),
            ("provider", [name]) => Some((format!("provider.{name}"), DefKind::Resource)),
            _ => None,
        };
        let at = named.map(|(name, kind)| push(out, name, kind, block));
        if kind == "module"
            && let [name] = labels.as_slice()
            && let Some(path) = source_of(block, source)
        {
            out.imports.push(Import {
                path,
                alias: Some(format!("module.{name}")),
                item: None,
                module_decl: false,
                run: false,
                from: None,
                nesting: 0,
                line: line_of(block),
            });
        }
        if let Some(inner) = block_body(block) {
            references(inner, source, at, out);
        }
    }
    out.reads.sort_by_key(|r| r.line);
}

fn push(out: &mut FileFacts, name: String, kind: DefKind, at: Node) -> usize {
    out.defs.push(Def {
        name,
        kind,
        owners: vec![],
        line: line_of(at),
        returns: None,
        extends: None,
        block: None,
        params: None,
        private: false,
        doc: vec![],
    });
    out.defs.len() - 1
}

/// The labels after a block's type: `"aws_instance"`, `"web"`.
fn labels(block: Node, source: &[u8]) -> Vec<String> {
    let mut cursor = block.walk();
    block
        .named_children(&mut cursor)
        .skip(1)
        .take_while(|n| matches!(n.kind(), "string_lit" | "identifier"))
        .map(|n| text(n, source).trim_matches('"').to_owned())
        .collect()
}

fn block_body(block: Node) -> Option<Node> {
    let mut cursor = block.walk();
    block
        .named_children(&mut cursor)
        .find(|n| n.kind() == "body")
}

/// The `source` of a `module` block when it is a folder of the tree:
/// `./modules/network`. A registry or a remote address is outside it.
fn source_of(block: Node, source: &[u8]) -> Option<String> {
    let body = block_body(block)?;
    let mut cursor = body.walk();
    let attr = body.named_children(&mut cursor).find(|a| {
        a.kind() == "attribute"
            && a.named_child(0)
                .is_some_and(|n| text(n, source) == "source")
    })?;
    let value = text(attr.named_child(1)?, source).trim().trim_matches('"');
    (value.starts_with("./") || value.starts_with("../")).then(|| value.to_owned())
}

/// Each reference under `node`: `var.region`, `aws_instance.web`,
/// `data.aws_ami.ubuntu`, `module.network` and, for the output it reads,
/// `module.network.subnet_id`.
fn references(node: Node, source: &[u8], from: Option<usize>, out: &mut FileFacts) {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        if n.kind() == "variable_expr"
            && let Some(names) = reference(n, source)
        {
            for name in names {
                out.reads.push(Call {
                    name,
                    owner: None,
                    qualifier: None,
                    member: false,
                    receiver: Receiver::Unchecked,
                    macro_call: false,
                    from,
                    nesting: 0,
                    line: line_of(n),
                    labels: None,
                });
            }
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
}

/// The attributes read after `root`. The grammar hangs those of an
/// operation's last operand (`var.b` in `var.a && var.b`, `!local.c`)
/// after the whole operation, so they are looked for there too.
fn attrs<'s>(root: Node, source: &'s [u8]) -> Vec<&'s str> {
    let mut node = root;
    loop {
        if node.next_named_sibling().is_some() {
            let mut attrs = vec![];
            let mut next = node.next_named_sibling();
            while let Some(n) = next.filter(|n| n.kind() == "get_attr") {
                attrs.extend(n.named_child(0).map(|i| text(i, source)));
                next = n.next_named_sibling();
            }
            return attrs;
        }
        match node.parent() {
            Some(p)
                if matches!(
                    p.kind(),
                    "binary_operation" | "unary_operation" | "operation"
                ) =>
            {
                node = p;
            }
            _ => return vec![],
        }
    }
}

/// The names the reference starting at `root` reads, by how many
/// attributes its kind takes.
fn reference(root: Node, source: &[u8]) -> Option<Vec<String>> {
    let head = text(root.named_child(0)?, source);
    let attrs = attrs(root, source);
    let take = |count: usize| -> Option<String> {
        (attrs.len() >= count).then(|| {
            std::iter::once(head)
                .chain(attrs[..count].iter().copied())
                .collect::<Vec<_>>()
                .join(".")
        })
    };
    match head {
        "data" => Some(vec![take(2)?]),
        "module" => Some([take(1), take(2)].into_iter().flatten().collect()),
        "each" | "count" | "path" | "terraform" | "self" => None,
        // `var.x`, `local.x`, `aws_instance.web`.
        _ => Some(vec![take(1)?]),
    }
}
