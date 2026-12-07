//! The languages loomgraph parses: a grammar and a query each.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;
use std::sync::OnceLock;
use tree_sitter::{Language, Query};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    Rust,
    Go,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Bash,
    Astro,
    Sql,
    Dart,
    C,
    Cpp,
    Kotlin,
    Swift,
    PowerShell,
    Nix,
    Css,
    ObjC,
    Java,
    CSharp,
    Php,
    Ruby,
    Scala,
    Groovy,
    Lua,
    Elixir,
    Zig,
    /// Terraform.
    Hcl,
    /// The scripts of a `package.json`.
    Npm,
    /// A GitHub Actions workflow: its jobs and what their steps run.
    Workflow,
}

impl Lang {
    pub const ALL: [Lang; 30] = [
        Lang::Rust,
        Lang::Go,
        Lang::TypeScript,
        Lang::Tsx,
        Lang::JavaScript,
        Lang::Python,
        Lang::Bash,
        Lang::Astro,
        Lang::Sql,
        Lang::Dart,
        Lang::C,
        Lang::Cpp,
        Lang::Kotlin,
        Lang::Swift,
        Lang::PowerShell,
        Lang::Nix,
        Lang::Css,
        Lang::ObjC,
        Lang::Java,
        Lang::CSharp,
        Lang::Php,
        Lang::Ruby,
        Lang::Scala,
        Lang::Groovy,
        Lang::Lua,
        Lang::Elixir,
        Lang::Zig,
        Lang::Hcl,
        Lang::Npm,
        Lang::Workflow,
    ];

    /// The language of a file, by its extension.
    #[must_use]
    pub fn of(path: &str) -> Option<Lang> {
        if path.rsplit('/').next() == Some("package.json") {
            return Some(Lang::Npm);
        }
        let ext = path.rsplit_once('.').map(|(_, e)| e);
        if path.contains(".github/workflows/") && matches!(ext, Some("yml" | "yaml")) {
            return Some(Lang::Workflow);
        }
        Some(match ext? {
            "rs" => Lang::Rust,
            "go" => Lang::Go,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "js" | "jsx" | "mjs" | "cjs" => Lang::JavaScript,
            "py" | "pyi" => Lang::Python,
            "sh" | "bash" => Lang::Bash,
            "astro" => Lang::Astro,
            "sql" => Lang::Sql,
            "dart" => Lang::Dart,
            "c" => Lang::C,
            "kt" | "kts" => Lang::Kotlin,
            "swift" => Lang::Swift,
            "ps1" | "psm1" => Lang::PowerShell,
            "nix" => Lang::Nix,
            "css" => Lang::Css,
            "m" | "mm" => Lang::ObjC,
            "java" => Lang::Java,
            "cs" => Lang::CSharp,
            "php" => Lang::Php,
            "rb" | "rake" => Lang::Ruby,
            "scala" | "sc" => Lang::Scala,
            "groovy" | "gvy" | "gradle" => Lang::Groovy,
            "lua" => Lang::Lua,
            "ex" | "exs" => Lang::Elixir,
            "zig" => Lang::Zig,
            "tf" | "tofu" => Lang::Hcl,
            // A header can be either; C++ reads C.
            "h" | "hh" | "hpp" | "hxx" | "cc" | "cpp" | "cxx" => Lang::Cpp,
            _ => return None,
        })
    }

    /// The language of the file at `full`, whose path in the tree is
    /// `path`: by its extension, or, when its name has none, by the program
    /// its first line names, as in `#!/usr/bin/env python3`.
    #[must_use]
    pub fn of_file(path: &str, full: &Path) -> Option<Lang> {
        Lang::of(path).or_else(|| {
            if !Lang::bare(path) {
                return None;
            }
            let mut head = [0; 128];
            let read = File::open(full).and_then(|mut f| f.read(&mut head)).ok()?;
            let line = head[..read].split(|&b| b == b'\n').next()?;
            Lang::of_shebang(std::str::from_utf8(line).ok()?)
        })
    }

    /// Whether the name of the file at `path` has no extension: a script
    /// may say its language in its first line instead.
    #[must_use]
    pub fn bare(path: &str) -> bool {
        !path.rsplit('/').next().unwrap_or(path).contains('.')
    }

    /// The language of a script whose first line is `line`: `#!/bin/sh`,
    /// `#!/usr/bin/env python3`, `#!/usr/bin/env -S node --flag`.
    #[must_use]
    pub fn of_shebang(line: &str) -> Option<Lang> {
        let mut words = line.strip_prefix("#!")?.split_whitespace();
        let mut program = words.next()?.rsplit('/').next()?;
        if program == "env" {
            program = words.find(|w| !w.starts_with('-') && !w.contains('='))?;
        }
        let name = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        Some(match name {
            "python" => Lang::Python,
            "sh" | "bash" | "dash" | "ksh" | "zsh" => Lang::Bash,
            "node" | "nodejs" => Lang::JavaScript,
            "ruby" => Lang::Ruby,
            "php" => Lang::Php,
            "lua" => Lang::Lua,
            "elixir" => Lang::Elixir,
            "pwsh" => Lang::PowerShell,
            _ => return None,
        })
    }

    /// The language of a file whose extension two languages share, by what
    /// it holds: a header that declares an `@interface` or a `@protocol` is
    /// Objective-C.
    #[must_use]
    pub fn refined(self, path: &str, text: &str) -> Lang {
        let objc = path.rsplit_once('.').is_some_and(|(_, ext)| ext == "h")
            && text.lines().any(|l| {
                let l = l.trim_start();
                l.starts_with("@interface") || l.starts_with("@protocol")
            });
        if self == Lang::Cpp && objc {
            Lang::ObjC
        } else {
            self
        }
    }

    /// Whether code in `self` can call into code in `other`: TypeScript and
    /// JavaScript import each other, so do C, C++ and Objective-C, a workflow
    /// runs npm scripts, and markup and scripts name CSS classes; other
    /// languages stay apart.
    #[must_use]
    pub fn reaches(self, other: Lang) -> bool {
        let c = |l| matches!(l, Lang::C | Lang::Cpp | Lang::ObjC);
        self == other
            || (self.ecma() && other.ecma())
            || (c(self) && c(other))
            || (self == Lang::Workflow && other == Lang::Npm)
            || (self.ecma() && other == Lang::Css)
    }

    /// Whether the code is ECMAScript, which TypeScript, JavaScript and the
    /// scripts of an Astro component all are: they import one another.
    #[must_use]
    pub fn ecma(self) -> bool {
        matches!(
            self,
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Astro
        )
    }

    /// Whether a function is callable only in its own file and in files that
    /// source it, as in a shell script.
    #[must_use]
    pub fn sourced(self) -> bool {
        matches!(self, Lang::Bash | Lang::PowerShell)
    }

    /// Whether a bare name reads only a constant of its own file, or one the
    /// file imports by name.
    #[must_use]
    pub fn reads_in_file(self) -> bool {
        self.ecma() || matches!(self, Lang::Python | Lang::Nix)
    }

    /// Whether a function defined inside another is local to it: a call
    /// from elsewhere never lands on it.
    #[must_use]
    pub fn local_functions(self) -> bool {
        matches!(self, Lang::Scala | Lang::Groovy | Lang::Lua)
    }

    /// Whether a function outside any type is seen only in its own file: a
    /// method of a Groovy script belongs to the script.
    #[must_use]
    pub fn script_functions(self) -> bool {
        self == Lang::Groovy
    }

    /// Whether a name is visible only where it is bound, in its own file,
    /// unless an import binds it: Nix scopes are lexical.
    #[must_use]
    pub fn lexical(self) -> bool {
        self == Lang::Nix
    }

    /// Whether a bare name inside a type can name a member without `this.`:
    /// a bare call lands on a method of the caller's type, of what it
    /// inherits or of a type around it, and a bare type name on a type
    /// nested in one around the code.
    #[must_use]
    pub fn implicit_this(self) -> bool {
        matches!(
            self,
            Lang::Dart
                | Lang::Cpp
                | Lang::Kotlin
                | Lang::Swift
                | Lang::Java
                | Lang::CSharp
                | Lang::Ruby
                | Lang::Scala
                | Lang::Groovy
                | Lang::Zig
        )
    }

    /// The name stored in the graph.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "rust",
            Lang::Go => "go",
            Lang::TypeScript | Lang::Tsx => "typescript",
            Lang::JavaScript => "javascript",
            Lang::Python => "python",
            Lang::Bash => "bash",
            Lang::Astro => "astro",
            Lang::Sql => "sql",
            Lang::Dart => "dart",
            Lang::C => "c",
            Lang::Cpp => "cpp",
            Lang::Kotlin => "kotlin",
            Lang::Swift => "swift",
            Lang::PowerShell => "powershell",
            Lang::Nix => "nix",
            Lang::Css => "css",
            Lang::ObjC => "objc",
            Lang::Java => "java",
            Lang::CSharp => "csharp",
            Lang::Php => "php",
            Lang::Ruby => "ruby",
            Lang::Scala => "scala",
            Lang::Groovy => "groovy",
            Lang::Lua => "lua",
            Lang::Elixir => "elixir",
            Lang::Zig => "zig",
            Lang::Hcl => "hcl",
            Lang::Npm => "npm",
            Lang::Workflow => "workflow",
        }
    }

    #[must_use]
    pub fn grammar(self) -> Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Go => tree_sitter_go::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx | Lang::Astro => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::Bash => tree_sitter_bash::LANGUAGE.into(),
            Lang::Sql => tree_sitter_sequel::LANGUAGE.into(),
            Lang::Dart => tree_sitter_dart::LANGUAGE.into(),
            Lang::C => tree_sitter_c::LANGUAGE.into(),
            Lang::Cpp => tree_sitter_cpp::LANGUAGE.into(),
            Lang::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
            Lang::Swift => tree_sitter_swift::LANGUAGE.into(),
            Lang::PowerShell => tree_sitter_powershell::LANGUAGE.into(),
            Lang::Nix => tree_sitter_nix::LANGUAGE.into(),
            Lang::Css => tree_sitter_css::LANGUAGE.into(),
            Lang::ObjC => tree_sitter_objc::LANGUAGE.into(),
            Lang::Java => tree_sitter_java::LANGUAGE.into(),
            Lang::CSharp => tree_sitter_c_sharp::LANGUAGE.into(),
            Lang::Php => tree_sitter_php::LANGUAGE_PHP.into(),
            Lang::Ruby => tree_sitter_ruby::LANGUAGE.into(),
            Lang::Scala => tree_sitter_scala::LANGUAGE.into(),
            Lang::Groovy => dekobon_tree_sitter_groovy::LANGUAGE.into(),
            Lang::Lua => tree_sitter_lua::LANGUAGE.into(),
            Lang::Elixir => tree_sitter_elixir::LANGUAGE.into(),
            Lang::Zig => tree_sitter_zig::LANGUAGE.into(),
            Lang::Hcl => tree_sitter_hcl::LANGUAGE.into(),
            Lang::Npm => tree_sitter_json::LANGUAGE.into(),
            Lang::Workflow => tree_sitter_yaml::LANGUAGE.into(),
        }
    }

    fn source(self) -> String {
        const ECMA: &str = include_str!("../queries/ecma.scm");
        const JSX: &str = include_str!("../queries/jsx.scm");
        const TS: &str = include_str!("../queries/typescript.scm");
        const C: &str = include_str!("../queries/c.scm");
        match self {
            Lang::Rust => include_str!("../queries/rust.scm").to_owned(),
            Lang::Go => include_str!("../queries/go.scm").to_owned(),
            Lang::TypeScript => [ECMA, TS].concat(),
            Lang::Tsx | Lang::Astro => [ECMA, TS, JSX].concat(),
            Lang::JavaScript => [ECMA, include_str!("../queries/javascript.scm"), JSX].concat(),
            Lang::Python => include_str!("../queries/python.scm").to_owned(),
            Lang::Bash => include_str!("../queries/bash.scm").to_owned(),
            Lang::Sql => include_str!("../queries/sql.scm").to_owned(),
            Lang::Dart => include_str!("../queries/dart.scm").to_owned(),
            Lang::C => C.to_owned(),
            Lang::Cpp => [C, include_str!("../queries/cpp.scm")].concat(),
            Lang::Kotlin => include_str!("../queries/kotlin.scm").to_owned(),
            Lang::Swift => include_str!("../queries/swift.scm").to_owned(),
            Lang::PowerShell => include_str!("../queries/powershell.scm").to_owned(),
            Lang::Nix => include_str!("../queries/nix.scm").to_owned(),
            Lang::Css => include_str!("../queries/css.scm").to_owned(),
            Lang::ObjC => [C, include_str!("../queries/objc.scm")].concat(),
            Lang::Java => include_str!("../queries/java.scm").to_owned(),
            Lang::CSharp => include_str!("../queries/csharp.scm").to_owned(),
            Lang::Php => include_str!("../queries/php.scm").to_owned(),
            Lang::Ruby => include_str!("../queries/ruby.scm").to_owned(),
            Lang::Scala => include_str!("../queries/scala.scm").to_owned(),
            Lang::Groovy => include_str!("../queries/groovy.scm").to_owned(),
            Lang::Lua => include_str!("../queries/lua.scm").to_owned(),
            Lang::Elixir => include_str!("../queries/elixir.scm").to_owned(),
            Lang::Zig => include_str!("../queries/zig.scm").to_owned(),
            Lang::Hcl => include_str!("../queries/hcl.scm").to_owned(),
            Lang::Npm => include_str!("../queries/npm.scm").to_owned(),
            Lang::Workflow => include_str!("../queries/workflow.scm").to_owned(),
        }
    }

    /// The place of the language in `Lang::ALL`. A `match` must name every
    /// variant, so a language added to the enum can't be left out here; a
    /// test checks that `Lang::ALL` lists it at this place.
    const fn index(self) -> usize {
        match self {
            Lang::Rust => 0,
            Lang::Go => 1,
            Lang::TypeScript => 2,
            Lang::Tsx => 3,
            Lang::JavaScript => 4,
            Lang::Python => 5,
            Lang::Bash => 6,
            Lang::Astro => 7,
            Lang::Sql => 8,
            Lang::Dart => 9,
            Lang::C => 10,
            Lang::Cpp => 11,
            Lang::Kotlin => 12,
            Lang::Swift => 13,
            Lang::PowerShell => 14,
            Lang::Nix => 15,
            Lang::Css => 16,
            Lang::ObjC => 17,
            Lang::Java => 18,
            Lang::CSharp => 19,
            Lang::Php => 20,
            Lang::Ruby => 21,
            Lang::Scala => 22,
            Lang::Groovy => 23,
            Lang::Lua => 24,
            Lang::Elixir => 25,
            Lang::Zig => 26,
            Lang::Hcl => 27,
            Lang::Npm => 28,
            Lang::Workflow => 29,
        }
    }

    /// The compiled query, built once per process. The queries ship inside
    /// the program and a test compiles each.
    ///
    /// # Panics
    /// The query doesn't compile against the grammar, or the language is
    /// not in `Lang::ALL`: a bug in loomgraph.
    pub fn query(self) -> &'static Query {
        static QUERIES: [OnceLock<Query>; Lang::ALL.len()] =
            [const { OnceLock::new() }; Lang::ALL.len()];
        QUERIES[self.index()].get_or_init(|| {
            Query::new(&self.grammar(), &self.source())
                .unwrap_or_else(|e| panic!("the {} query does not compile: {e}", self.name()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Lang;

    #[test]
    fn a_script_names_its_language_in_its_first_line() {
        for (line, lang) in [
            ("#!/bin/sh", Some(Lang::Bash)),
            ("#!/bin/bash -e", Some(Lang::Bash)),
            ("#! /usr/bin/env bash", Some(Lang::Bash)),
            ("#!/usr/bin/env python3", Some(Lang::Python)),
            ("#!/usr/bin/python3.12 -u", Some(Lang::Python)),
            (
                "#!/usr/bin/env -S PYTHONPATH=. python3 -u",
                Some(Lang::Python),
            ),
            ("#!/usr/bin/env node", Some(Lang::JavaScript)),
            ("#!/usr/bin/env ruby", Some(Lang::Ruby)),
            ("#!/usr/bin/env perl", None),
            ("# not a shebang", None),
            ("", None),
        ] {
            assert_eq!(Lang::of_shebang(line), lang, "{line}");
        }
    }

    #[test]
    fn only_a_name_with_no_extension_is_bare() {
        assert!(Lang::bare("bin/tool"));
        assert!(Lang::bare("scripts.d/tool"));
        assert!(!Lang::bare("bin/tool.py"));
        assert!(!Lang::bare(".bashrc"));
    }

    #[test]
    fn every_query_compiles() {
        for lang in Lang::ALL {
            let _ = lang.query();
        }
    }

    /// A language left out of `Lang::ALL`, or listed twice, moves the ones
    /// after it off their place: `query()` keeps each language's query at
    /// the place `index` gives, in a table as long as `Lang::ALL`.
    #[test]
    fn every_language_is_in_all_at_its_place() {
        for (at, lang) in Lang::ALL.into_iter().enumerate() {
            assert_eq!(
                lang.index(),
                at,
                "{lang:?} is not at its place in Lang::ALL"
            );
        }
    }
}
