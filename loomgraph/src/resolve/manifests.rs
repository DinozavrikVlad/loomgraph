//! What the manifests say: the packages a `Cargo.toml` names and depends
//! on, and the Rust packages each file can call into.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use super::Source;
use crate::lang::Lang;

/// The packages a Cargo.toml depends on, each as the code names it and as
/// the package is named, with `_` for `-`: a key of a dependency table, and
/// its `package = "…"` when it renames one.
pub(super) fn cargo_dependencies(text: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut table = String::new();
    for line in text.lines().map(|l| uncommented(l.trim(), "#")) {
        if let Some(header) = line.strip_prefix('[') {
            header.trim_end_matches(']').trim().clone_into(&mut table);
            // `[dependencies.foo]` names its package in the header.
            if let Some((t, name)) = table.rsplit_once("dependencies.")
                && (t.is_empty() || t.ends_with('-') || t.ends_with('.'))
            {
                let name = unquoted(name).replace('-', "_");
                out.push((name.clone(), name));
            }
            continue;
        }
        let deps = table == "dependencies"
            || table.ends_with(".dependencies")
            || table.ends_with("-dependencies");
        if !deps || table.starts_with("workspace") {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().split('.').next().unwrap_or_default();
        let renamed = value.split_once("package").and_then(|(_, rest)| {
            let rest = rest.trim_start().strip_prefix('=')?.trim_start();
            let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            rest[1..].split(quote).next()
        });
        let key = unquoted(key).replace('-', "_");
        let package = renamed.map_or_else(|| key.clone(), |p| unquoted(p).replace('-', "_"));
        out.push((key, package));
    }
    out
}

/// A Rust package's directory and the package directories its code can
/// call.
pub(super) type Reach = (Rc<str>, Rc<BTreeSet<String>>);

/// For each file in a Rust package, its package and what it can call: the
/// package itself and what it depends on, also through the packages it
/// depends on (a re-export reaches further than the manifest says).
pub(super) fn rust_reach(
    sources: &[Source],
    crates: &BTreeMap<String, String>,
    deps: &BTreeMap<String, Vec<(String, String)>>,
) -> Vec<Option<Reach>> {
    let mut by_dir: BTreeMap<&str, Reach> = BTreeMap::new();
    for dir in deps.keys() {
        let mut seen = BTreeSet::from([dir.clone()]);
        let mut todo = vec![dir.clone()];
        while let Some(d) = todo.pop() {
            for (_, name) in deps.get(&d).into_iter().flatten() {
                if let Some(dep) = crates.get(name)
                    && seen.insert(dep.clone())
                {
                    todo.push(dep.clone());
                }
            }
        }
        by_dir.insert(dir, (Rc::from(dir.as_str()), Rc::new(seen)));
    }
    sources
        .iter()
        .map(|s| {
            if s.lang != Some(Lang::Rust) {
                return None;
            }
            by_dir
                .iter()
                .filter(|(d, _)| d.is_empty() || s.path.starts_with(&format!("{d}/")))
                .max_by_key(|(d, _)| d.len())
                .map(|(_, r)| r.clone())
        })
        .collect()
}

/// The `name` of the `[package]` table of a Cargo.toml.
pub(super) fn cargo_package_name(text: &str) -> Option<String> {
    let mut table = "";
    for line in text.lines().map(|l| uncommented(l.trim(), "#")) {
        if line.starts_with('[') {
            table = line;
        } else if table == "[package]"
            && let Some(value) = line.strip_prefix("name")
            && let Some(value) = value.trim_start().strip_prefix('=')
        {
            return Some(unquoted(value).to_owned());
        }
    }
    None
}

/// `line` of a manifest up to its comment, which starts with `marker`
/// outside quotes.
pub(super) fn uncommented<'a>(line: &'a str, marker: &str) -> &'a str {
    let mut quote = None;
    for (at, c) in line.char_indices() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            None if line[at..].starts_with(marker) => return line[..at].trim_end(),
            _ => {}
        }
    }
    line
}

/// A manifest's value without the quotes of either kind around it.
pub(super) fn unquoted(value: &str) -> &str {
    let value = value.trim();
    ['"', '\'']
        .into_iter()
        .find_map(|q| value.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::cargo_dependencies;

    #[test]
    fn dependencies_with_comments_and_single_quotes_are_read() {
        let text = "[dependencies] # local\nfoo-bar = { path = '../a' } # a\nbaz = { package = 'qux', path = '../b' }\n";
        let named = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            cargo_dependencies(text),
            [named("foo_bar", "foo_bar"), named("baz", "qux")]
        );
    }
}
