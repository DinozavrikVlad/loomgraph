//! Rust: `mod` and `use`, and calls through a module path.

use std::collections::HashMap;

use super::usetree::{expand_use, segments};
use super::{Binding, Resolver, Target, Through, dir_of, join, normalize, one};
use crate::extract::{Call, DefKind, Import};
use crate::lang::Lang;

impl Resolver<'_> {
    /// A call through a module path, `shop_tax::rate()`,
    /// `crate::store::open()` or `super::helper()`, read like a `use`.
    pub(super) fn rust_path_call(
        &self,
        fi: usize,
        call: &Call,
        bindings: &[Binding],
        all: &[usize],
    ) -> Through {
        // `Vec::<u8>` is the module path `Vec`.
        let head = call.qualifier.as_deref().unwrap_or_default();
        let head = head.split('<').next().unwrap_or_default();
        let segs: Vec<String> = segments(head).collect();
        let Some(first) = segs.first().map(String::as_str) else {
            return Through::Other;
        };
        if first == "Self" || bindings.iter().any(|b| b.alias.as_deref() == Some(first)) {
            return Through::Other;
        }
        let path = &self.sources[fi].path;
        if segs.iter().all(|s| s == "super") && segs.len() <= call.nesting as usize {
            // Out of an inline module, into the same file.
            let found: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| self.defs[c].file == fi && self.def(c).kind != DefKind::Method)
                .collect();
            return Through::Module(one(&found));
        }
        let b = self.rust_use(path, &segs, None, call.nesting);
        if b.item.is_some() || (matches!(b.target, Target::External(_)) && segs.len() == 1) {
            return Through::Other;
        }
        let files = self.target_files(&b.target);
        let top = |files: &[usize]| -> Vec<usize> {
            all.iter()
                .copied()
                .filter(|&c| files.contains(&self.defs[c].file) && self.def(c).owners.is_empty())
                .collect()
        };
        let mut found = top(&files);
        if found.is_empty() {
            // Not defined in the module, so in compiling code it is
            // re-exported there: `pub use tax::*` or `pub use tax::rate`.
            let from: Vec<usize> = files
                .iter()
                .flat_map(|&f| &self.bindings[f])
                .filter(|rb| match &rb.alias {
                    None => rb.item.is_none(),
                    Some(alias) => *alias == call.name,
                })
                .flat_map(|rb| self.target_files(&rb.target))
                .collect();
            found = top(&from);
        }
        Through::Module(one(&found))
    }

    /// The directory that holds the submodules of the module in `path`. A
    /// crate root keeps them beside it: `lib.rs`, `main.rs`, and each file of
    /// a package's `tests/`, `examples/`, `benches/` and `src/bin/`, whose
    /// `mod common;` is `tests/common/mod.rs`.
    fn rust_module_dir(&self, path: &str) -> String {
        let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
        let root = matches!(file, "lib.rs" | "main.rs" | "mod.rs") || {
            let (package, sub) = match dir.rsplit_once('/') {
                Some((up, "bin")) if up == "src" || up.ends_with("/src") => (dir_of(up), "src/bin"),
                Some((up, sub)) => (up, sub),
                None => ("", dir),
            };
            matches!(sub, "tests" | "examples" | "benches" | "src/bin")
                && self.rust_crates.values().any(|d| d == package)
        };
        if root {
            dir.to_owned()
        } else {
            join(dir, file.trim_end_matches(".rs"))
        }
    }

    /// The file of module `dir/name`, if the tree has one.
    fn rust_module_file(&self, dir: &str, name: &str) -> Option<String> {
        [
            join(dir, &format!("{name}.rs")),
            join(dir, &format!("{name}/mod.rs")),
        ]
        .into_iter()
        .find(|p| self.exists(p))
    }

    /// The file of the module whose submodules live in `dir`.
    fn rust_file_of_dir(&self, dir: &str) -> Option<String> {
        for root in ["lib.rs", "main.rs", "mod.rs"] {
            let p = join(dir, root);
            if self.exists(&p) {
                return Some(p);
            }
        }
        let (parent, name) = dir.rsplit_once('/').unwrap_or(("", dir));
        let p = join(parent, &format!("{name}.rs"));
        self.exists(&p).then_some(p)
    }

    /// Which file's `mod` declares each Rust module file.
    pub(super) fn module_parents(&self) -> HashMap<usize, usize> {
        let mut parents = HashMap::new();
        for (fi, s) in self.sources.iter().enumerate() {
            if s.lang != Some(Lang::Rust) {
                continue;
            }
            for i in s.facts.imports.iter().filter(|i| i.module_decl) {
                if let Some(Binding {
                    target: Target::File(p),
                    ..
                }) = self.rust_import(&s.path, i).first()
                    && let Some(&child) = self.by_path.get(p.as_str())
                    && child != fi
                {
                    parents.entry(child).or_insert(fi);
                }
            }
        }
        parents
    }

    /// The file of the test, example or bin crate that `path` is part of,
    /// through the `mod` items that lead to it; `None` in a library or
    /// `main.rs` crate.
    fn rust_test_root(&self, path: &str) -> Option<String> {
        let mut at = *self.by_path.get(path)?;
        for _ in 0..16 {
            match self.rust_parent.get(&at) {
                Some(&up) => at = up,
                None => break,
            }
        }
        let root = &self.sources[at].path;
        let name = root.rsplit('/').next().unwrap_or(root);
        let crate_root = !matches!(name, "lib.rs" | "main.rs" | "mod.rs")
            && self.rust_module_dir(root) == dir_of(root);
        crate_root.then(|| root.clone())
    }

    /// The directory of the package `name` stands for in the file at
    /// `path`: a dependency its package renames, else a package by its name.
    fn rust_crate_dir(&self, path: &str, name: &str) -> Option<&String> {
        let renamed = self
            .rust_package_dir(path)
            .and_then(|dir| self.rust_renamed.get(dir))
            .and_then(|names| names.get(name));
        self.rust_crates.get(renamed.map_or(name, String::as_str))
    }

    /// The directory of the package the file at `path` is in.
    fn rust_package_dir(&self, path: &str) -> Option<&String> {
        self.rust_crates
            .values()
            .filter(|dir| dir.is_empty() || path.starts_with(&format!("{dir}/")))
            .max_by_key(|dir| dir.len())
    }

    fn rust_crate_src(&self, path: &str) -> Option<String> {
        self.rust_package_dir(path).map(|dir| join(dir, "src"))
    }

    pub(super) fn rust_import(&self, path: &str, i: &Import) -> Vec<Binding> {
        if i.module_decl {
            let file = match &i.item {
                Some(p) => normalize(&join(dir_of(path), p)).filter(|p| self.exists(p)),
                None => self.rust_module_file(&self.rust_module_dir(path), &i.path),
            };
            return vec![Binding {
                alias: Some(i.path.clone()),
                item: None,
                target: file.map_or(Target::Nowhere, Target::File),
                ..Binding::default()
            }];
        }
        expand_use(&i.path)
            .into_iter()
            .map(|(segments, alias)| self.rust_use(path, &segments, alias, i.nesting))
            .collect()
    }

    /// `nesting` is how many inline modules the `use` sits in.
    fn rust_use(
        &self,
        path: &str,
        segments: &[String],
        alias: Option<String>,
        nesting: u32,
    ) -> Binding {
        let last = segments.last().cloned().unwrap_or_default();
        let glob = last == "*";
        let alias = if glob {
            None
        } else {
            alias.or(Some(last.clone()))
        };
        let first = segments.first().map_or("", String::as_str);
        let mut rest = &segments[segments.len().min(1)..];
        let mut root_file = None;
        let start = match first {
            // In a test, example or bin crate, `crate` is that crate's file.
            "crate" => match self.rust_test_root(path) {
                Some(root) => {
                    let dir = dir_of(&root).to_owned();
                    root_file = Some(root);
                    Some(dir)
                }
                None => self.rust_crate_src(path),
            },
            "self" => Some(self.rust_module_dir(path)),
            "super" => {
                let mut up = 1;
                while rest.first().is_some_and(|s| s == "super") {
                    up += 1;
                    rest = &rest[1..];
                }
                // Inline modules (`mod tests { … }`) are climbed out of
                // first, and they all live in this file.
                let mut dir = self.rust_module_dir(path);
                if up <= nesting {
                    return Binding {
                        alias,
                        item: (!glob).then(|| last.clone()),
                        target: Target::File(path.to_owned()),
                        ..Binding::default()
                    };
                }
                for _ in nesting..up {
                    dir = dir_of(&dir).to_owned();
                }
                Some(dir)
            }
            "std" | "core" | "alloc" => {
                return Binding {
                    alias,
                    item: None,
                    target: Target::Nowhere,
                    ..Binding::default()
                };
            }
            // A submodule of this module, named without `self::`.
            name if self
                .rust_module_file(&self.rust_module_dir(path), name)
                .is_some() =>
            {
                rest = segments;
                Some(self.rust_module_dir(path))
            }
            name => match self.rust_crate_dir(path, name) {
                Some(dir) => Some(join(dir, "src")),
                None => {
                    return Binding {
                        alias,
                        item: None,
                        target: Target::External(format!("module:rust:{name}")),
                        ..Binding::default()
                    };
                }
            },
        };
        let Some(mut dir) = start else {
            return Binding {
                alias,
                item: None,
                target: Target::Nowhere,
                ..Binding::default()
            };
        };
        let mut file = root_file.or_else(|| self.rust_file_of_dir(&dir));
        let mut used = 0;
        for seg in rest {
            match self.rust_module_file(&dir, seg) {
                Some(f) => {
                    file = Some(f);
                    dir = join(&dir, seg);
                    used += 1;
                }
                None => break,
            }
        }
        let item = (!glob && used < rest.len()).then(|| last.clone());
        Binding {
            alias,
            item,
            target: file.map_or(Target::Nowhere, Target::File),
            ..Binding::default()
        }
    }
}
