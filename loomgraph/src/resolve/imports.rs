//! What an import names, in each language but Lua, Elixir, Terraform and
//! Rust, which have files of their own.

use std::collections::BTreeSet;

use super::{Binding, Resolver, Source, Target, dir_of, join, normalize};
use crate::extract::Import;
use crate::lang::Lang;

impl Resolver<'_> {
    pub(super) fn import(&self, s: &Source, i: &Import) -> Vec<Binding> {
        let mut found = match s.lang {
            Some(Lang::Rust) => self.rust_import(&s.path, i),
            Some(Lang::Go) => vec![self.go_import(i)],
            Some(Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Astro) => {
                vec![self.ecma_import(&s.path, i)]
            }
            Some(Lang::Python) => vec![self.python_import(&s.path, i)],
            Some(Lang::Bash | Lang::PowerShell | Lang::Npm | Lang::Workflow) => {
                vec![self.bash_import(&s.path, i)]
            }
            Some(Lang::Dart) => vec![self.dart_import(&s.path, i)],
            // `@import UIKit;` names a framework, `#import "x.h"` a file.
            Some(Lang::ObjC) if !i.path.contains(['.', '/']) => vec![Binding {
                target: Target::External(format!("module:objc:{}", i.path)),
                ..Binding::default()
            }],
            Some(Lang::C | Lang::Cpp | Lang::Css | Lang::ObjC) => {
                vec![self.c_include(&s.path, i)]
            }
            Some(Lang::Kotlin) => vec![self.kotlin_import(i)],
            Some(Lang::Scala) => vec![self.scala_import(i)],
            Some(lang @ (Lang::Java | Lang::Groovy)) => vec![self.java_import(lang, i)],
            Some(Lang::CSharp) => vec![self.csharp_import(i)],
            Some(Lang::Php) => vec![self.php_import(&s.path, i)],
            Some(Lang::Ruby) => vec![self.ruby_require(&s.path, i)],
            Some(Lang::Lua) => vec![self.lua_require(i)],
            Some(Lang::Elixir) => vec![self.elixir_import(i)],
            Some(Lang::Zig) => vec![self.zig_import(&s.path, i)],
            Some(Lang::Hcl) => vec![self.hcl_module(&s.path, i)],
            Some(Lang::Nix) => vec![self.nix_import(&s.path, i)],
            Some(Lang::Swift) => vec![Binding {
                target: Target::External(format!("module:swift:{}", i.path)),
                ..Binding::default()
            }],
            Some(Lang::Sql) | None => vec![],
        };
        for b in &mut found {
            b.line = i.line;
            b.module_decl = i.module_decl;
            b.run = i.run;
            b.from = i.from;
        }
        found
    }

    // Shell

    /// `source lib.sh`, `. "$DIR/lib.sh"`, `./deploy.sh`, `bash x.sh`, and in
    /// PowerShell `. $PSScriptRoot\lib.ps1`. A
    /// leading variable is taken for the script's own directory, the usual
    /// `$(dirname "$0")`; then the root is tried.
    fn bash_import(&self, path: &str, i: &Import) -> Binding {
        let spec: String = i
            .path
            .chars()
            .filter(|c| !matches!(c, '"' | '\''))
            .map(|c| if c == '\\' { '/' } else { c })
            .collect();
        let rest = strip_expansions(&spec);
        let target = if rest.contains('$') || rest.starts_with(['/', '~']) || rest.is_empty() {
            Target::Nowhere
        } else {
            [join(dir_of(path), rest), rest.to_owned()]
                .iter()
                .filter_map(|p| normalize(p))
                .find(|p| self.exists(p))
                .map_or(Target::Nowhere, Target::File)
        };
        Binding {
            target,
            ..Binding::default()
        }
    }

    // Dart

    /// `package:app/x.dart` is `lib/x.dart` under the `pubspec.yaml` named
    /// `app`; another path is relative to the file; `dart:` is the SDK.
    fn dart_import(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let target = if let Some(rest) = spec.strip_prefix("package:") {
            let (package, file) = rest.split_once('/').unwrap_or((rest, ""));
            match self.dart_packages.get(package) {
                Some(dir) => {
                    let p = join(&join(dir, "lib"), file);
                    if self.exists(&p) {
                        Target::File(p)
                    } else {
                        Target::Nowhere
                    }
                }
                None => Target::External(format!("module:dart:{package}")),
            }
        } else if spec.starts_with("dart:") {
            Target::Nowhere
        } else {
            normalize(&join(dir_of(path), spec))
                .filter(|p| self.exists(p))
                .map_or(Target::Nowhere, Target::File)
        };
        Binding {
            alias: i.alias.clone(),
            target,
            ..Binding::default()
        }
    }

    // Kotlin

    /// `import a.b.Name`: the file `a/b/Name.kt` if the tree has exactly
    /// one, as the usual layout puts it; else the one Kotlin file that
    /// defines `Name` at its top; else a library outside.
    fn kotlin_import(&self, i: &Import) -> Binding {
        let spec = i.path.trim_end_matches(".*");
        let tail = format!("/{}.kt", spec.replace('.', "/"));
        let by_path: Vec<String> = self
            .by_path
            .keys()
            .filter(|p| p.ends_with(&tail))
            .map(|p| (*p).to_owned())
            .collect();
        let name = spec.rsplit('.').next().unwrap_or(spec);
        let by_name: Vec<String> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter(|&&c| {
                self.sources[self.defs[c].file].lang == Some(Lang::Kotlin)
                    && self.def(c).owners.is_empty()
            })
            .map(|&c| self.sources[self.defs[c].file].path.clone())
            .collect();
        let target = if let [one] = by_path.as_slice() {
            Target::File(one.clone())
        } else if let [one] = by_name.as_slice() {
            Target::File(one.clone())
        } else {
            let mut parts = spec.split('.');
            let first = parts.next().unwrap_or(spec);
            let module = match (first, parts.next()) {
                ("com" | "org" | "io" | "net" | "dev" | "me", Some(second)) => {
                    format!("{first}.{second}")
                }
                _ => first.to_owned(),
            };
            Target::External(format!("module:kotlin:{module}"))
        };
        Binding {
            target,
            ..Binding::default()
        }
    }

    // Scala

    /// `import a.b.Strings`: the file `a/b/Strings.scala` if the tree has
    /// exactly one, as the usual layout puts it, else the one Scala file
    /// that defines `Strings` at its top. `import a.b.Limits.check` takes
    /// `check` from the file of `Limits`, and `import a.b.Limits._` imports
    /// that file. A whole package, the standard library and Java's give no
    /// edge; another library is a module.
    fn scala_import(&self, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let file = |dotted: &str| -> Option<String> {
            let tails = ["scala", "sc"].map(|ext| format!("/{}.{ext}", dotted.replace('.', "/")));
            let by_path: Vec<&&str> = self
                .by_path
                .keys()
                .filter(|p| tails.iter().any(|t| p.ends_with(t.as_str())))
                .collect();
            if let [one] = by_path.as_slice() {
                return Some((**one).to_owned());
            }
            let name = dotted.rsplit('.').next().unwrap_or(dotted);
            let by_name: BTreeSet<String> = self
                .by_name
                .get(name)
                .into_iter()
                .flatten()
                .filter(|&&c| {
                    self.sources[self.defs[c].file].lang == Some(Lang::Scala)
                        && self.def(c).kind.is_type()
                        && self.def(c).owners.is_empty()
                })
                .map(|&c| self.sources[self.defs[c].file].path.clone())
                .collect();
            let mut by_name = by_name.into_iter();
            match (by_name.next(), by_name.next()) {
                (Some(one), None) => Some(one),
                _ => None,
            }
        };
        let wildcard = i.alias.as_deref() == Some("*");
        let (head, last) = spec.rsplit_once('.').unwrap_or(("", spec));
        let member = !wildcard && last.starts_with(char::is_lowercase);
        let found = if member {
            file(head)
        } else {
            file(spec).filter(|_| !wildcard || last.starts_with(char::is_uppercase))
        };
        // `import com.example.util`: a package of the tree, no file.
        let package = |dotted: &str| {
            let dir = dotted.replace('.', "/");
            self.by_dir
                .keys()
                .any(|d| *d == dir || d.ends_with(&format!("/{dir}")))
        };
        let first = spec.split('.').next().unwrap_or(spec);
        let target = match found {
            Some(f) => Target::File(f),
            None if matches!(first, "scala" | "java" | "javax" | "jdk")
                || wildcard
                || package(spec)
                || package(head) =>
            {
                Target::Nowhere
            }
            None => {
                let mut parts = spec.split('.');
                let module = match (parts.next(), parts.next()) {
                    (Some(a @ ("com" | "org" | "io" | "net" | "dev" | "me")), Some(b)) => {
                        format!("{a}.{b}")
                    }
                    _ => first.to_owned(),
                };
                Target::External(format!("module:scala:{module}"))
            }
        };
        let (alias, item) = match (member, &i.alias) {
            (true, alias) => (
                Some(alias.clone().unwrap_or_else(|| last.to_owned())),
                Some(last.to_owned()),
            ),
            // `{Strings => S}`: `S(…)` builds a `Strings`.
            (false, Some(alias)) if !wildcard => (Some(alias.clone()), Some(last.to_owned())),
            _ => (None, None),
        };
        Binding {
            alias,
            item,
            target,
            ..Binding::default()
        }
    }

    // Nix

    /// `./tools.nix`, `../hosts/laptop` (its `default.nix`), relative to
    /// the file; `pkgs.git` is a package from nixpkgs.
    fn nix_import(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let target = if let Some(package) = spec.strip_prefix("pkgs.") {
            Target::External(format!("module:nix:{package}"))
        } else if spec.contains('$') || !spec.starts_with('.') {
            Target::Nowhere
        } else {
            normalize(&join(dir_of(path), spec))
                .into_iter()
                .flat_map(|p| [join(&p, "default.nix"), p].into_iter().rev())
                .find(|p| self.exists(p))
                .map_or(Target::Nowhere, Target::File)
        };
        Binding {
            alias: i.alias.clone(),
            item: i.item.clone(),
            target,
            ..Binding::default()
        }
    }

    // Java and Groovy

    /// `import a.b.Strings;`: the file `a/b/Strings.java` (`.groovy`) if the
    /// tree has exactly one, as the usual layout puts it, else the one file
    /// of the language that defines the type `Strings` at its top. A static
    /// import names a member of such a class. The standard library gives no
    /// edge; another class from outside is a module.
    fn java_import(&self, lang: Lang, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let file = |dotted: &str| -> Option<String> {
            let tail = format!("/{}.{}", dotted.replace('.', "/"), lang.name());
            if let Some(one) = self.ending(&tail) {
                return Some(one);
            }
            let name = dotted.rsplit('.').next().unwrap_or(dotted);
            let by_name: Vec<String> = self
                .by_name
                .get(name)
                .into_iter()
                .flatten()
                .filter(|&&c| {
                    self.sources[self.defs[c].file].lang == Some(lang)
                        && self.def(c).kind.is_type()
                        && self.def(c).owners.is_empty()
                })
                .map(|&c| self.sources[self.defs[c].file].path.clone())
                .collect();
            match by_name.as_slice() {
                [one] => Some(one.clone()),
                _ => None,
            }
        };
        let class = spec.rsplit_once('.').map_or(spec, |(head, _)| head);
        let found = (i.alias.as_deref() != Some("*"))
            .then(|| file(spec).or_else(|| file(class)))
            .flatten();
        let first = spec.split('.').next().unwrap_or(spec);
        let target = match found {
            Some(f) => Target::File(f),
            None if matches!(first, "java" | "javax" | "jdk" | "sun") => Target::Nowhere,
            None if lang == Lang::Groovy && first == "groovy" => Target::Nowhere,
            None if i.alias.as_deref() == Some("*") => Target::Nowhere,
            None => {
                let mut parts = spec.split('.');
                let module = match (parts.next(), parts.next()) {
                    (Some(a @ ("com" | "org" | "io" | "net" | "dev" | "me")), Some(b)) => {
                        format!("{a}.{b}")
                    }
                    _ => first.to_owned(),
                };
                Target::External(format!("module:{}:{module}", lang.name()))
            }
        };
        Binding {
            alias: i.item.as_ref().and(i.alias.clone()),
            item: i.item.clone(),
            target,
            ..Binding::default()
        }
    }

    // C#

    /// `using App.Util;`: the namespace, when files in the tree declare it;
    /// `using static App.Util.Strings;`: the one C# file that defines the
    /// type at its top. `System` and `Microsoft` give no edge; another
    /// namespace from outside is a module.
    fn csharp_import(&self, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let name = spec.rsplit('.').next().unwrap_or(spec);
        let types: Vec<String> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter(|&&c| {
                self.sources[self.defs[c].file].lang == Some(Lang::CSharp)
                    && self.def(c).kind.is_type()
                    && self.def(c).owners.is_empty()
            })
            .map(|&c| self.sources[self.defs[c].file].path.clone())
            .collect();
        let first = spec.split('.').next().unwrap_or(spec);
        let target = if self.namespaces.contains_key(spec) {
            Target::Namespace(format!("namespace:csharp:{spec}"))
        } else if let [one] = types.as_slice() {
            Target::File(one.clone())
        } else if matches!(first, "System" | "Microsoft") {
            Target::Nowhere
        } else {
            Target::External(format!("module:csharp:{first}"))
        };
        Binding {
            alias: i.alias.clone(),
            target,
            ..Binding::default()
        }
    }

    // PHP

    /// `require __DIR__ . '/x.php'`: a file, found like a C include.
    /// `use App\Util\Strings;`: the file whose path ends `App/Util/Strings.php`,
    /// `Util/Strings.php` or `Strings.php`, the longest that is one file, as
    /// PSR-4 lays classes out; else the one PHP file that defines the name
    /// at its top; else a package from outside, by its vendor.
    fn php_import(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.trim_start_matches('\\');
        let target = if spec.contains(['/', '.']) {
            self.c_include(path, i).target
        } else {
            let parts: Vec<&str> = spec.split('\\').collect();
            let by_path = (0..parts.len())
                .find_map(|skip| self.ending(&format!("/{}.php", parts[skip..].join("/"))));
            let name = parts.last().copied().unwrap_or(spec);
            let by_name: BTreeSet<String> = self
                .by_name
                .get(name)
                .into_iter()
                .flatten()
                .filter(|&&c| {
                    self.sources[self.defs[c].file].lang == Some(Lang::Php)
                        && self.def(c).owners.is_empty()
                })
                .map(|&c| self.sources[self.defs[c].file].path.clone())
                .collect();
            let by_name: Vec<String> = by_name.into_iter().collect();
            match (by_path.as_ref(), by_name.as_slice()) {
                (Some(f), _) | (None, [f]) => Target::File(f.clone()),
                _ => Target::External(format!("module:php:{}", parts[0])),
            }
        };
        Binding {
            alias: i.alias.clone(),
            item: i.item.clone(),
            target,
            ..Binding::default()
        }
    }

    // Ruby

    /// `require_relative "util/strings"` and `require "app/runner"`: the
    /// file next to this one, else under `lib/` or the root, as a load path
    /// would hold it; else a gem.
    fn ruby_require(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.trim_end_matches(".rb");
        let file = format!("{spec}.rb");
        let found = [join(dir_of(path), &file), join("lib", &file), file.clone()]
            .iter()
            .filter_map(|p| normalize(p))
            .find(|p| self.exists(p));
        let target = match found {
            Some(f) => Target::File(f),
            None if spec.starts_with('.') => Target::Nowhere,
            None => Target::External(format!(
                "module:ruby:{}",
                spec.split('/').next().unwrap_or(spec)
            )),
        };
        Binding {
            target,
            ..Binding::default()
        }
    }

    // Zig

    /// `@import("util/strings.zig")`: the file next to this one. A package
    /// is outside the tree; `std`, `builtin` and `root` are nowhere.
    fn zig_import(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let file = spec
            .rsplit_once('.')
            .is_some_and(|(_, ext)| matches!(ext, "zig" | "zon"));
        let target = if file {
            normalize(&join(dir_of(path), spec))
                .filter(|p| self.exists(p))
                .map_or(Target::Nowhere, Target::File)
        } else if matches!(spec, "std" | "builtin" | "root") {
            Target::Nowhere
        } else {
            Target::External(format!("module:zig:{spec}"))
        };
        Binding {
            alias: i.alias.clone(),
            item: i.item.clone(),
            target,
            ..Binding::default()
        }
    }

    // C and C++

    /// `#include "x.h"` or a CSS `@import "x.css"`: next to the file, from
    /// the root, or the one file in the tree whose path ends so. The include path of the build is
    /// unknown.
    fn c_include(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let near = [join(dir_of(path), spec), spec.to_owned()]
            .into_iter()
            .filter_map(|p| normalize(&p))
            .find(|p| self.exists(p));
        let target = near.or_else(|| self.ending(&format!("/{}", spec.trim_start_matches("./"))));
        Binding {
            target: target.map_or(Target::Nowhere, Target::File),
            ..Binding::default()
        }
    }

    // Go

    fn go_import(&self, i: &Import) -> Binding {
        let path = i.path.as_str();
        let alias = match i.alias.as_deref() {
            Some("_" | ".") => None,
            Some(a) => Some(a.to_owned()),
            None => path.rsplit('/').next().map(str::to_owned),
        };
        for (module, dir) in &self.go_modules {
            let rest = if path == module {
                Some("")
            } else {
                path.strip_prefix(&format!("{module}/"))
            };
            if let Some(rest) = rest {
                let pkg = join(dir, rest);
                if self.by_dir.contains_key(&pkg) {
                    return Binding {
                        alias,
                        item: None,
                        target: Target::Package(format!("{pkg}/")),
                        ..Binding::default()
                    };
                }
            }
        }
        let first = path.split('/').next().unwrap_or(path);
        let target = if first.contains('.') {
            Target::External(format!("module:go:{path}"))
        } else {
            Target::Nowhere
        };
        Binding {
            alias,
            item: None,
            target,
            ..Binding::default()
        }
    }

    // JavaScript and TypeScript

    fn ecma_file(&self, base: &str) -> Option<String> {
        const EXTS: [&str; 8] = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];
        if self.exists(base) {
            return Some(base.to_owned());
        }
        let stem = ["js", "jsx", "mjs", "cjs"]
            .iter()
            .find_map(|e| base.strip_suffix(&format!(".{e}")))
            .unwrap_or(base);
        EXTS.iter()
            .map(|e| format!("{stem}.{e}"))
            .chain(EXTS.iter().map(|e| format!("{base}/index.{e}")))
            .find(|p| self.exists(p))
    }

    fn ecma_import(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let target = if spec.starts_with('.') {
            normalize(&join(dir_of(path), spec))
                .and_then(|p| self.ecma_file(&p))
                .map_or(Target::Nowhere, Target::File)
        } else if let Some(rest) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
            // A path alias to the project's `src`, the common setting.
            let mut dir = dir_of(path);
            loop {
                if let Some(f) = self.ecma_file(&join(&join(dir, "src"), rest)) {
                    break Target::File(f);
                }
                if dir.is_empty() {
                    break Target::Nowhere;
                }
                dir = dir_of(dir);
            }
        } else {
            let mut parts = spec.split('/');
            let first = parts.next().unwrap_or(spec);
            let name = if first.starts_with('@') {
                format!("{first}/{}", parts.next().unwrap_or_default())
            } else {
                first.to_owned()
            };
            Target::External(format!("module:javascript:{name}"))
        };
        Binding {
            alias: i.alias.clone(),
            item: i.item.clone(),
            target,
            ..Binding::default()
        }
    }

    // Python

    fn python_module(&self, base: &str, dotted: &str) -> Option<String> {
        let rel = dotted.replace('.', "/");
        let stem = join(base, &rel);
        [
            format!("{stem}.py"),
            format!("{stem}/__init__.py"),
            format!("{stem}.pyi"),
        ]
        .into_iter()
        .find(|p| self.exists(p))
    }

    /// The file of a module path as written, `..models` or `app.models`.
    fn python_find(&self, path: &str, spec: &str) -> Option<String> {
        let dots = spec.len() - spec.trim_start_matches('.').len();
        let dotted = &spec[dots..];
        if dots > 0 {
            let mut base = dir_of(path).to_owned();
            for _ in 1..dots {
                base = dir_of(&base).to_owned();
            }
            if dotted.is_empty() {
                return [join(&base, "__init__.py")]
                    .into_iter()
                    .find(|p| self.exists(p));
            }
            return self.python_module(&base, dotted);
        }
        // An absolute import is looked up from each folder above the file:
        // the tree may hold several projects, or keep its code under `src`,
        // which its tests beside it import once it is installed.
        let mut base = dir_of(path).to_owned();
        loop {
            if let Some(f) = self
                .python_module(&base, dotted)
                .or_else(|| self.python_module(&join(&base, "src"), dotted))
            {
                return Some(f);
            }
            if base.is_empty() {
                return None;
            }
            base = dir_of(&base).to_owned();
        }
    }

    fn python_import(&self, path: &str, i: &Import) -> Binding {
        let spec = i.path.as_str();
        let external = || {
            let top = spec.split('.').next().unwrap_or(spec);
            Target::External(format!("module:python:{top}"))
        };
        let Some(alias) = i.alias.clone() else {
            // `import a.b`
            let target = self
                .python_find(path, spec)
                .map_or_else(external, Target::File);
            let alias = (!spec.contains('.')).then(|| spec.to_owned());
            return Binding {
                alias,
                item: None,
                target,
                ..Binding::default()
            };
        };
        let Some(item) = i.item.clone() else {
            // `import a.b as c`
            return Binding {
                alias: Some(alias),
                item: None,
                target: self
                    .python_find(path, spec)
                    .map_or_else(external, Target::File),
                ..Binding::default()
            };
        };
        // `from a import b`: `b` is a module if the tree has `a/b.py`.
        let sub = if spec.ends_with('.') {
            format!("{spec}{item}")
        } else {
            format!("{spec}.{item}")
        };
        if let Some(f) = self.python_find(path, &sub) {
            return Binding {
                alias: Some(alias),
                item: None,
                target: Target::File(f),
                ..Binding::default()
            };
        }
        match self.python_find(path, spec) {
            Some(f) => Binding {
                alias: Some(alias),
                item: Some(item),
                target: Target::File(f),
                ..Binding::default()
            },
            None if spec.starts_with('.') => Binding {
                alias: Some(alias),
                item: Some(item),
                target: Target::Nowhere,
                ..Binding::default()
            },
            None => Binding {
                alias: Some(alias),
                item: Some(item),
                target: external(),
                ..Binding::default()
            },
        }
    }
}

/// `${DIR}/lib/x.sh`, `$(dirname "$0")/x.sh` → `lib/x.sh`, `x.sh`: drops
/// the expansions a path starts with.
fn strip_expansions(mut s: &str) -> &str {
    loop {
        let end = if let Some(rest) = s.strip_prefix("${") {
            rest.find('}').map(|e| e + 3)
        } else if let Some(rest) = s.strip_prefix("$(") {
            let mut depth = 1;
            rest.char_indices()
                .find(|&(_, c)| {
                    depth += match c {
                        '(' => 1,
                        ')' => -1,
                        _ => 0,
                    };
                    depth == 0
                })
                .map(|(e, _)| e + 3)
        } else if let Some(rest) = s.strip_prefix('$') {
            let e = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            (e > 0).then_some(e + 1)
        } else {
            None
        };
        let Some(end) = end else { return s };
        s = s[end..].trim_start_matches('/');
    }
}
