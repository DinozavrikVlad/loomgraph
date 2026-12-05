//! What a Groovy file holds beyond its query: its `import`s, read the way
//! Java's are.

use tree_sitter::Node;

use crate::extract::{Import, line_of, text};

/// Each Groovy `import`, in the form a Java import takes: `import static
/// a.b.Strings.trim` is `a.b.Strings` with the item and alias `trim`, a
/// wildcard (`a.b.*`) is `a.b` with the alias `*`, and `import a.b.C as D`
/// is `a.b.C` with the item `C` and the alias `D`.
pub(crate) fn imports(root: Node, source: &[u8]) -> Vec<Import> {
    let mut found = vec![];
    let mut cursor = root.walk();
    for node in root.named_children(&mut cursor) {
        if node.kind() != "import_declaration" {
            continue;
        }
        let Some(name) = node.child_by_field_name("name") else {
            continue;
        };
        let name: String = text(name, source).split_whitespace().collect();
        let alias = node
            .child_by_field_name("alias")
            .map(|a| text(a, source).to_owned());
        let words: Vec<&str> = text(node, source).split_whitespace().collect();
        let fixed = words.get(1) == Some(&"static");
        let wildcard = text(node, source).trim_end().ends_with('*');
        let (head, last) = name.rsplit_once('.').unwrap_or(("", &name));
        let (path, alias, item) = match (wildcard, fixed) {
            (true, _) => (name.clone(), Some("*".to_owned()), None),
            (false, true) => (
                head.to_owned(),
                Some(alias.unwrap_or_else(|| last.to_owned())),
                Some(last.to_owned()),
            ),
            (false, false) => {
                let item = alias.is_some().then(|| last.to_owned());
                (name.clone(), alias, item)
            }
        };
        found.push(Import {
            path,
            alias,
            item,
            line: line_of(node),
            ..Import::default()
        });
    }
    found
}
