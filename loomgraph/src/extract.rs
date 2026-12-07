//! What one source file holds, read with its language's query: the
//! definitions, the calls, the imports and the type relations. Names are not
//! resolved here; that takes the whole tree (see `resolve`).

use serde::{Deserialize, Serialize};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Parser, Query, QueryCursor, QueryMatch};

use crate::lang::Lang;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DefKind {
    Function,
    Method,
    Type,
    Interface,
    Module,
    Macro,
    Constant,
    /// A script of `package.json`.
    Script,
    /// A CSS class, named with its dot: `.card`.
    Class,
    /// A Terraform resource, data source or provider.
    Resource,
}

impl DefKind {
    fn parse(name: &str) -> Option<DefKind> {
        Some(match name {
            "function" => DefKind::Function,
            "method" => DefKind::Method,
            "type" => DefKind::Type,
            "interface" => DefKind::Interface,
            "module" => DefKind::Module,
            "macro" => DefKind::Macro,
            "constant" => DefKind::Constant,
            "script" => DefKind::Script,
            "class" => DefKind::Class,
            // A Terraform resource is no query's: `hcl` makes it.
            _ => return None,
        })
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            DefKind::Function => "function",
            DefKind::Method => "method",
            DefKind::Type => "type",
            DefKind::Interface => "interface",
            DefKind::Module => "module",
            DefKind::Macro => "macro",
            DefKind::Constant => "constant",
            DefKind::Script => "script",
            DefKind::Class => "class",
            DefKind::Resource => "resource",
        }
    }

    /// Whether a call can land on a definition of this kind: a type counts,
    /// since `Foo(…)`, `new Foo()` and `Foo { … }` build one.
    #[must_use]
    pub fn callable(self) -> bool {
        matches!(
            self,
            DefKind::Function | DefKind::Method | DefKind::Type | DefKind::Macro | DefKind::Script
        )
    }

    #[must_use]
    pub fn is_type(self) -> bool {
        matches!(self, DefKind::Type | DefKind::Interface)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Def {
    pub name: String,
    pub kind: DefKind,
    /// The names this definition sits in, outermost first: `["Store"]` for
    /// a method of `Store`.
    pub owners: Vec<String>,
    /// 1-based.
    pub line: u32,
    /// The type a method declares it returns: Java, C#, PHP.
    pub returns: Option<String>,
    /// The type a C# extension method or a Kotlin extension function
    /// extends: `Foo` of `this Foo x`, of `fun Foo.bar()`.
    pub extends: Option<String>,
    /// The receiver of the closure a Kotlin function takes last: `Foo` of
    /// `body: Foo.() -> Unit`.
    pub block: Option<String>,
    /// A Swift function's parameters, whose labels are part of its name.
    pub params: Option<Vec<Param>>,
    /// Seen only in its own file: a Lua `local` function, or a function of
    /// a `local` table the file doesn't return.
    pub private: bool,
    /// The words of the comment written just above it, or of a Python
    /// docstring: what a question in words can find it by.
    pub doc: Vec<String>,
    /// The first sentence of that docstring or comment, for `explain`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

/// A parameter as a Swift call names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    /// The argument label, `_` for none.
    pub label: String,
    /// A call may leave it out: it has a default value, or takes a closure
    /// a trailing closure may give.
    pub optional: bool,
    /// It takes many values, `Int...`.
    pub many: bool,
    /// The type it is declared with, Swift: `NameSpecification`.
    pub ty: Option<String>,
    /// The type of one value of an array it takes, `Element` of
    /// `[Element]` or `Element...`.
    pub item: Option<String>,
}

/// A Swift initializer: the type it builds, `Outer::Inner` when nested,
/// and its parameters. It has no node; `Foo(…)` and `.init(…)` reach the
/// type.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Init {
    pub owner: String,
    pub params: Vec<Param>,
}

/// Where Swift's `.f(…)` sits, which says the type `f` is a member of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Context {
    /// A value of the declared type: `let x: Foo = .f()`, `return .f()`;
    /// with the type of one value where it is an array, `[Foo]`.
    Type(String, Option<String>),
    /// The argument of the label (`_` for none) to a call: the type its
    /// parameter is declared with. The call is pending until settled.
    Argument(Receiver, String),
    /// A value in an array literal: the type of one value of the array
    /// the context expects.
    Element(Box<Context>),
}

impl Def {
    /// The name inside its file: `Store::save`.
    #[must_use]
    pub fn qualified(&self) -> String {
        let mut parts = self.owners.clone();
        parts.push(self.name.clone());
        parts.join("::")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub name: String,
    /// The qualifier written before the name, last segment only.
    pub owner: Option<String>,
    /// A Rust path before the name, whole: `crate::store` in
    /// `crate::store::open()`.
    pub qualifier: Option<String>,
    /// Made through a receiver (`x.save()`), so it can only land on a method.
    pub member: bool,
    /// What the receiver is known to be, where the language declares it.
    pub receiver: Receiver,
    /// A Rust macro invocation, `name!(…)`: only a macro fits, and only a
    /// macro is called this way.
    pub macro_call: bool,
    /// The innermost definition the call sits in, as an index into `defs`;
    /// `None` at the top level of the file.
    pub from: Option<usize>,
    /// How many inline module definitions the call sits in.
    pub nesting: u32,
    pub line: u32,
    /// A Swift call's argument labels, `_` for none; a trailing closure is
    /// not counted.
    pub labels: Option<Vec<String>>,
}

/// The value a method is called on, as far as the file tells.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Receiver {
    /// Not a call through a value, or a language whose values this doesn't
    /// type: any method of the name may fit.
    #[default]
    Unchecked,
    /// A value of the named type: only its methods and its ancestors' fit.
    Typed(String),
    /// What another call returns: `b` in `a.b().c()`, or in
    /// `var x = a.b(); x.c()`. Its method's declared return type decides.
    Result(Box<Call>),
    /// A call's result while the file is read: the bytes of that call.
    /// Settled to `Result` or `Unknown` before the facts leave this module.
    Pending(usize, usize),
    /// A value of no type the file declares (a literal, an expression, an
    /// untyped variable): nothing fits.
    Unknown,
    /// Field `name` of a value: `self.store` where the struct is declared
    /// in another file, `app.counter`. The field's declared type decides.
    Field(Box<Receiver>, String),
    /// A bare call inside a Kotlin closure passed to the call inside:
    /// `row()` in `table { row() }`. The receiver of the closure that
    /// call's function takes (`TableDsl` of `TableDsl.() -> Unit`) is tried
    /// first, then the name as if unchecked.
    Block(Box<Receiver>),
    /// Swift's `.f(…)`, written without a type: a member of the type its
    /// context expects.
    Expected(Box<Context>),
}

/// A field a struct declares, with the type it is declared with: Rust and
/// Go.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub owner: String,
    pub name: String,
    pub ty: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RelationKind {
    Implements,
    Inherits,
}

impl RelationKind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            RelationKind::Implements => "implements",
            RelationKind::Inherits => "inherits",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    pub kind: RelationKind,
    pub from: String,
    pub to: String,
    pub line: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Import {
    /// As written: `crate::store::{Store, open}`, `./util`, `..models`.
    pub path: String,
    pub alias: Option<String>,
    pub item: Option<String>,
    /// A Rust `mod name;`.
    pub module_decl: bool,
    /// A shell script run as a program: nothing it defines is visible here.
    pub run: bool,
    /// For a run, the definition it is run from, as an index into `defs`.
    pub from: Option<usize>,
    /// How many inline module definitions the import sits in.
    pub nesting: u32,
    pub line: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileFacts {
    pub defs: Vec<Def>,
    pub calls: Vec<Call>,
    /// Reads of a constant, shaped like calls: `tax.Rate`, `crate::LIMIT`.
    pub reads: Vec<Call>,
    pub relations: Vec<Relation>,
    pub imports: Vec<Import>,
    /// The namespaces the file's code is declared in: C#.
    pub namespaces: Vec<String>,
    pub fields: Vec<Field>,
    /// Swift: the initializers, which have no node.
    pub inits: Vec<Init>,
    /// Rust: the macros the file defines that write a function it names.
    pub fn_macros: Vec<crate::rust_macros::FnMacro>,
    /// Rust: the macros the file invokes where an item goes.
    pub macro_items: Vec<crate::rust_macros::MacroItem>,
    /// Lua: the table the file returns, which `require` gives.
    pub exports: Option<String>,
}

/// One query match, reduced to what the rest of this module needs.
pub(crate) struct Hit<'t> {
    pub(crate) category: String,
    pub(crate) node: Node<'t>,
    pub(crate) pattern: usize,
    pub(crate) captures: BTreeMap<String, String>,
    /// Where the `@name` capture starts, 1-based: the line a compiler
    /// names for a definition, past its annotations and attributes.
    pub(crate) name_line: Option<u32>,
}

/// Parses `source` as `lang`. A file the grammar can't fully parse still
/// gives what its readable parts hold: tree-sitter recovers from errors.
#[must_use]
pub fn extract(lang: Lang, source: &str) -> FileFacts {
    if lang == Lang::Astro {
        let (code, tags, classes) = crate::astro::script(source);
        let mut facts = parse(lang, &code);
        facts.reads.extend(classes.into_iter().map(|t| Call {
            name: t.name,
            owner: Some("class".to_owned()),
            line: t.line,
            ..Call::default()
        }));
        class_reads(&mut facts);
        facts.calls.extend(tags.into_iter().map(|t| Call {
            name: t.name,
            owner: t.owner,
            line: t.line,
            ..Call::default()
        }));
        facts.calls.sort_by_key(|c| c.line);
        return facts;
    }
    let mut facts = parse(lang, source);
    if matches!(lang, Lang::TypeScript | Lang::Tsx | Lang::JavaScript) {
        class_reads(&mut facts);
    }
    if lang == Lang::Css {
        // `.card.wide` holds `.card`, yet neither belongs to the other.
        for d in facts.defs.iter_mut().filter(|d| d.kind == DefKind::Class) {
            d.name.insert(0, '.');
            d.owners.clear();
        }
    }
    if lang == Lang::Npm {
        npm_scripts(source, &mut facts);
    }
    if lang == Lang::Workflow {
        workflow_steps(&mut facts);
    }
    if lang == Lang::Nix {
        nix_units(&mut facts);
        nix_packages(source, &mut facts);
    }
    if lang == Lang::Sql {
        for d in &mut facts.defs {
            d.name = sql_name(&d.name);
        }
        for c in facts.calls.iter_mut().chain(&mut facts.reads) {
            c.name = sql_name(&c.name);
        }
    }
    facts
}

/// What each script of a `package.json` runs: `npm run other` is a call,
/// a file it names (`node scripts/check.mjs`) is a run.
fn npm_scripts(source: &str, facts: &mut FileFacts) {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(source) else {
        return;
    };
    let Some(scripts) = json.get("scripts").and_then(|s| s.as_object()) else {
        return;
    };
    let commands: Vec<(usize, u32, String)> = facts
        .defs
        .iter()
        .enumerate()
        .filter_map(|(di, def)| {
            let command = scripts.get(&def.name)?.as_str()?;
            Some((di, def.line, command.to_owned()))
        })
        .collect();
    for (di, line, command) in commands {
        command_uses(&command, Some(di), line, facts);
    }
}

/// A workflow's `run:` steps, captured whole as runs: each becomes what
/// its command calls and runs.
fn workflow_steps(facts: &mut FileFacts) {
    let steps = std::mem::take(&mut facts.imports);
    for step in steps {
        command_uses(&step.path, step.from, step.line, facts);
    }
}

/// The npm scripts a shell command starts and the files it names.
fn command_uses(command: &str, from: Option<usize>, line: u32, facts: &mut FileFacts) {
    const CODE: [&str; 10] = [
        "js", "mjs", "cjs", "ts", "mts", "cts", "sh", "py", "ps1", "bash",
    ];
    let words: Vec<&str> = command
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')'))
        .map(|w| w.trim_matches(['"', '\'']))
        .filter(|w| !w.is_empty())
        .collect();
    for (i, word) in words.iter().enumerate() {
        let next = |k: usize| words.get(i + k).copied().unwrap_or_default();
        let called = match (*word, next(1)) {
            ("npm" | "pnpm" | "yarn" | "bun", "run" | "run-script") => Some(next(2)),
            ("npm", "test" | "t") => Some("test"),
            ("npm", n @ ("start" | "stop" | "restart")) => Some(n),
            _ => None,
        };
        if let Some(name) = called.filter(|n| !n.is_empty() && !n.starts_with('-')) {
            facts.calls.push(Call {
                name: name.to_owned(),
                owner: Some("scripts".to_owned()),
                from,
                line,
                ..Call::default()
            });
        }
        let file = word.rsplit_once('.').is_some_and(|(stem, ext)| {
            CODE.contains(&ext) && !stem.is_empty() && !word.starts_with('-')
        });
        if file && !word.contains(['$', '*']) {
            facts.imports.push(Import {
                path: (*word).to_owned(),
                run: true,
                from,
                line,
                ..Import::default()
            });
        }
    }
}

/// The CSS classes a string names, read like constants: the words of a
/// `class` attribute or a `classList` call, the dotted names of a selector.
/// Each becomes `.name`, as the CSS side names it.
fn class_reads(facts: &mut FileFacts) {
    let reads = std::mem::take(&mut facts.reads);
    for read in reads {
        let names: Vec<String> = match read.owner.as_deref() {
            Some("class" | "className" | "classList") => read
                .name
                .split_whitespace()
                .filter(|w| is_class_name(w))
                .map(|w| format!(".{w}"))
                .collect(),
            Some("querySelector" | "querySelectorAll" | "closest" | "matches") => read
                .name
                .split('.')
                .skip(1)
                .map(|rest| {
                    rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                        .next()
                        .unwrap_or_default()
                })
                .filter(|w| is_class_name(w))
                .map(|w| format!(".{w}"))
                .collect(),
            _ => {
                facts.reads.push(read);
                continue;
            }
        };
        for name in names {
            facts.reads.push(Call {
                name,
                owner: None,
                qualifier: None,
                ..read.clone()
            });
        }
    }
    facts.reads.sort_by_key(|c| c.line);
}

/// `card`, `-wide`, `btn_2`: what a CSS class name can be without escapes.
fn is_class_name(word: &str) -> bool {
    word.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '-')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// A systemd unit takes the name systemd gives it: `ws-queue` under
/// `systemd.timers` is `ws-queue.timer`.
fn nix_units(facts: &mut FileFacts) {
    for d in &mut facts.defs {
        if d.kind != DefKind::Script {
            continue;
        }
        let Some(unit) = d.owners.first().and_then(|o| o.strip_suffix('s')) else {
            continue;
        };
        d.name = format!("{}.{unit}", d.name.trim_matches('"'));
        d.owners.clear();
    }
}

/// The packages a Nix file takes from nixpkgs: `pkgs.ripgrep`, the names in
/// `with pkgs; [ git ripgrep ]`, `pkgs.python3` in
/// `pkgs.python3.withPackages (…)`. A `pkgs.x` applied to an argument is a
/// function (`pkgs.writeShellScript "x" …`), not a package; a name in a
/// `with pkgs;` list that the file binds itself is that binding.
fn nix_packages(source: &str, facts: &mut FileFacts) {
    const NOT_PACKAGES: [&str; 6] = ["lib", "stdenv", "system", "path", "config", "formats"];
    const METHODS: [&str; 6] = [
        "override",
        "overrideAttrs",
        "overrideDerivation",
        "overridePythonAttrs",
        "withPackages",
        "withPlugins",
    ];
    let mut parser = Parser::new();
    if parser.set_language(&Lang::Nix.grammar()).is_err() {
        return;
    }
    let Some(tree) = parser.parse(source, None) else {
        return;
    };
    let bytes = source.as_bytes();
    let text = |n: Node| n.utf8_text(bytes).unwrap_or_default().to_owned();
    let is_pkgs =
        |n: Option<Node>| n.is_some_and(|n| n.kind() == "variable_expression" && text(n) == "pkgs");
    let mut found: Vec<(String, u32)> = vec![];
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        let mut cursor = node.walk();
        stack.extend(node.named_children(&mut cursor));
        match node.kind() {
            "select_expression" if is_pkgs(node.child_by_field_name("expression")) => {
                let Some(path) = node.child_by_field_name("attrpath") else {
                    continue;
                };
                let mut cursor = path.walk();
                let mut attrs: Vec<String> = path
                    .children_by_field_name("attr", &mut cursor)
                    .take_while(|a| a.kind() == "identifier")
                    .map(text)
                    .collect();
                let applied = node.parent().is_some_and(|p| {
                    p.kind() == "apply_expression"
                        && p.child_by_field_name("function") == Some(node)
                });
                if applied {
                    if attrs.last().is_some_and(|a| METHODS.contains(&a.as_str())) {
                        attrs.pop();
                    } else {
                        continue;
                    }
                }
                if attrs
                    .first()
                    .is_some_and(|a| !NOT_PACKAGES.contains(&a.as_str()))
                {
                    found.push((attrs.join("."), line_of(node)));
                }
            }
            "with_expression" if is_pkgs(node.child_by_field_name("environment")) => {
                let Some(list) = node
                    .child_by_field_name("body")
                    .filter(|b| b.kind() == "list_expression")
                else {
                    continue;
                };
                let mut cursor = list.walk();
                for element in list.named_children(&mut cursor) {
                    let own = facts.defs.iter().any(|d| d.name == text(element));
                    if element.kind() == "variable_expression" && !own {
                        found.push((text(element), line_of(element)));
                    }
                }
            }
            _ => {}
        }
    }
    for (name, line) in found {
        facts.imports.push(Import {
            path: format!("pkgs.{name}"),
            line,
            ..Import::default()
        });
    }
    facts.imports.sort_by_key(|i| i.line);
}

/// `"Users"` → `Users`, `Users` → `users`: an unquoted SQL name is folded
/// to lower case, as Postgres does.
fn sql_name(name: &str) -> String {
    let quoted = name.trim_matches(['"', '`', '[', ']']);
    if quoted.len() == name.len() {
        name.to_lowercase()
    } else {
        quoted.to_owned()
    }
}

fn parse(lang: Lang, source: &str) -> FileFacts {
    let mut parser = Parser::new();
    if parser.set_language(&lang.grammar()).is_err() {
        return FileFacts::default();
    }
    let Some(tree) = parser.parse(source, None) else {
        return FileFacts::default();
    };
    let bytes = source.as_bytes();
    let hits = dedupe(query_hits(lang.query(), tree.root_node(), bytes, LAYER));
    let code = Code::new(tree.root_node(), bytes);
    // A node both a function and a constant is a function: a query can't
    // say "any value but a function".
    let functions: BTreeSet<(usize, usize)> = hits
        .iter()
        .filter(|h| h.category == "definition.function")
        .map(|h| (h.node.start_byte(), h.node.end_byte()))
        .collect();
    let mut hits: Vec<Hit> = hits
        .into_iter()
        .filter(|h| {
            h.category != "definition.constant"
                || !functions.contains(&(h.node.start_byte(), h.node.end_byte()))
        })
        .collect();
    if matches!(
        lang,
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript | Lang::Astro
    ) {
        crate::ecma::value_reads(tree.root_node(), &code, lang == Lang::Astro, &mut hits);
    }
    let mut out = facts(lang, &hits, tree.root_node(), &code);
    if lang != Lang::Sql {
        embedded_tables(tree.root_node(), bytes, &mut out);
    }
    match lang {
        Lang::Rust => {
            out.fields = crate::receiver::rust_fields(tree.root_node(), &code);
            (out.fn_macros, out.macro_items) = crate::rust_macros::scan(tree.root_node(), bytes);
        }
        Lang::Go => out.fields = crate::receiver::go_fields(tree.root_node(), &code),
        Lang::Scala => out.imports = crate::scala::imports(tree.root_node(), bytes),
        Lang::Groovy => out.imports = crate::groovy::imports(tree.root_node(), bytes),
        Lang::Lua => crate::lua::facts(tree.root_node(), &code, &mut out),
        Lang::Elixir => crate::elixir::facts(tree.root_node(), bytes, &mut out),
        Lang::Zig => crate::zig::facts(tree.root_node(), &code, &mut out),
        Lang::Hcl => crate::hcl::facts(tree.root_node(), &code, &mut out),
        Lang::Swift => out.inits = crate::receiver::swift::inits(tree.root_node(), &code),
        _ => {}
    }
    out
}

/// The tables and views a string of code creates: a Go or Rust store
/// keeps its schema as `CREATE TABLE` in a string, and a question about
/// where a table lives names the table.
fn embedded_tables(root: Node, source: &[u8], out: &mut FileFacts) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if !node.kind().contains("string") {
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
            continue;
        }
        let text = node.utf8_text(source).unwrap_or_default();
        if !text.to_ascii_lowercase().contains("create table") {
            continue;
        }
        // Without its quotes: to SQL a backtick opens a quoted name.
        let quotes = ['"', '\'', '`'];
        let inside = match (text.find(quotes), text.rfind(quotes)) {
            (Some(start), Some(end)) if start < end => &text[start + 1..end],
            _ => text,
        };
        let raw = node.kind().contains("raw") || text.contains('\n');
        let sql = if raw {
            inside.to_owned()
        } else {
            inside.replace("\\n", "\n").replace("\\t", "\t")
        };
        let at = line_of(node);
        for d in parse(Lang::Sql, &sql).defs {
            if d.kind == DefKind::Type {
                out.defs.push(Def {
                    name: sql_name(&d.name),
                    line: if raw { at + d.line - 1 } else { at },
                    ..d
                });
            }
        }
    }
}

/// How many levels of the tree one pass of the query starts matches in.
const LAYER: u32 = 64;

/// Every match of `query` under `root`. One pass keeps each open match
/// above a node alive over it, so a chain `a.b().b()…` costs the square of
/// its depth: a tree deeper than `layer` is read in passes that each start
/// matches in `layer` + 1 levels. A match on a layer's last level is found
/// twice, and `dedupe` keeps one.
fn query_hits<'t>(query: &Query, root: Node<'t>, bytes: &[u8], layer: u32) -> Vec<Hit<'t>> {
    let names = query.capture_names();
    let mut cursor = QueryCursor::new();
    let starts = layer_starts(root, layer);
    if starts.len() > 1 {
        cursor.set_max_start_depth(Some(layer));
    }
    let mut hits = vec![];
    for start in starts {
        let mut matches = cursor.matches(query, start, bytes);
        while let Some(m) = matches.next() {
            hits.extend(hit(m, names, bytes));
        }
    }
    hits
}

/// `root`, then each node a multiple of `layer` levels below it.
fn layer_starts(root: Node<'_>, layer: u32) -> Vec<Node<'_>> {
    let mut starts = vec![root];
    let mut walk = root.walk();
    let mut depth = 0u32;
    loop {
        if walk.goto_first_child() {
            depth += 1;
            if depth.is_multiple_of(layer) {
                starts.push(walk.node());
            }
            continue;
        }
        loop {
            if depth == 0 {
                return starts;
            }
            if walk.goto_next_sibling() {
                if depth.is_multiple_of(layer) {
                    starts.push(walk.node());
                }
                break;
            }
            walk.goto_parent();
            depth -= 1;
        }
    }
}

fn hit<'t>(m: &QueryMatch<'_, 't>, names: &[&str], bytes: &[u8]) -> Option<Hit<'t>> {
    let mut category = None;
    let mut captures = BTreeMap::new();
    let mut name_line = None;
    for c in m.captures() {
        let name = names[c.index as usize];
        if name.starts_with('_') {
            continue;
        }
        if name == "name" {
            name_line = Some(line_of(c.node));
        }
        if name.contains('.') || matches!(name, "scope" | "import" | "namespace") {
            category = Some((name, c.node));
        } else {
            let text = c.node.utf8_text(bytes).unwrap_or_default();
            captures.insert(name.to_owned(), text.to_owned());
        }
    }
    let (name, node) = category?;
    Some(Hit {
        category: name.to_owned(),
        node,
        pattern: m.pattern_index,
        captures,
        name_line,
    })
}

/// Keeps one hit per node and category: the one with more captures, then
/// the one whose pattern comes first. Imports are told apart by what they
/// capture too, since one statement binds several names.
fn dedupe(hits: Vec<Hit<'_>>) -> Vec<Hit<'_>> {
    let mut best: BTreeMap<(usize, usize, String, String), Hit> = BTreeMap::new();
    for hit in hits {
        let detail = if hit.category.starts_with("import") {
            format!("{:?}", hit.captures)
        } else {
            String::new()
        };
        let key = (
            hit.node.start_byte(),
            hit.node.end_byte(),
            hit.category.clone(),
            detail,
        );
        match best.get(&key) {
            Some(old)
                if (old.captures.len(), std::cmp::Reverse(old.pattern))
                    >= (hit.captures.len(), std::cmp::Reverse(hit.pattern)) => {}
            _ => {
                best.insert(key, hit);
            }
        }
    }
    best.into_values().collect()
}

/// Nodes a definition sits in that a comment above it is written over:
/// `export function f`, `const X = …` in TypeScript or Go, a decorated
/// Python function.
const WRAPPERS: &[&str] = &[
    "export_statement",
    "decorated_definition",
    "lexical_declaration",
    "variable_declaration",
    "variable_declarator",
    "type_declaration",
    "const_declaration",
    "var_declaration",
    "expression_statement",
];

/// What may stand between a comment and what it is about.
const ANNOTATIONS: &[&str] = &[
    "attribute_item",
    "attribute_list",
    "decorator",
    "annotation",
    "marker_annotation",
];

/// The words of the comments right above `node` (no blank line between),
/// and of a Python docstring, and the first sentence of the docstring or
/// else of the comments. A comment on the module (`//!`, `/*!`) is the
/// file's, not the first item's.
fn doc_words<'t>(node: Node<'t>, source: &Code<'t>) -> (Vec<String>, String) {
    let mut text = String::new();
    // Nearest first, as the walk below finds them.
    let mut comments: Vec<&str> = vec![];
    let mut at = node;
    loop {
        let mut row = at.start_position().row;
        let mut prev = source.prev_sibling(at);
        while let Some(p) = prev {
            if ANNOTATIONS.contains(&p.kind()) {
                row = p.start_position().row;
            } else if p.kind().contains("comment") && last_row(p) + 1 >= row {
                let comment = p.utf8_text(source).unwrap_or_default();
                if comment.starts_with("//!") || comment.starts_with("/*!") {
                    break;
                }
                text.push_str(comment);
                text.push('\n');
                // A Rust line comment ends with its newline.
                comments.push(comment.trim_end_matches(['\r', '\n']));
                row = p.start_position().row;
            } else {
                break;
            }
            prev = source.prev_sibling(p);
        }
        match source.parent(at) {
            Some(parent)
                if text.is_empty()
                    && WRAPPERS.contains(&parent.kind())
                    && (parent.start_position().row == at.start_position().row
                        || parent.kind() == "decorated_definition") =>
            {
                at = parent;
            }
            _ => break,
        }
    }
    if let Some(first) = node
        .child_by_field_name("body")
        .and_then(|b| b.named_child(0))
        .filter(|f| f.kind() == "expression_statement")
        .and_then(|f| f.named_child(0))
        .filter(|s| s.kind() == "string")
    {
        let docstring = first.utf8_text(source).unwrap_or_default();
        text.push_str(docstring);
        comments = vec![docstring];
    }
    let mut words: Vec<String> = vec![];
    for w in crate::query::words(&text) {
        if w.chars().count() >= 2 && !crate::query::is_stopword(&w) && !words.contains(&w) {
            words.push(w);
        }
    }
    comments.reverse();
    (words, first_sentence(&comments.join("\n")))
}

/// Marks that open or close a comment or a docstring, longest first.
const COMMENT_MARKS: [&str; 15] = [
    "r\"\"\"", "\"\"\"", "'''", "--[[", "///", "//!", "/**", "/*!", "//", "/*", "*/", "--", "#",
    "*", "\"",
];

/// The first sentence of a comment or a docstring, without its marks and
/// at most 160 characters long: what `explain` shows under the node.
fn first_sentence(text: &str) -> String {
    let mut joined = String::new();
    for line in text.lines() {
        let mut rest = line.trim();
        while let Some(mark) = COMMENT_MARKS.iter().find(|m| rest.starts_with(**m)) {
            rest = rest[mark.len()..].trim_start();
        }
        while let Some(mark) = COMMENT_MARKS.iter().find(|m| rest.ends_with(**m)) {
            rest = rest[..rest.len() - mark.len()].trim_end();
        }
        if rest.is_empty() {
            if joined.is_empty() {
                continue;
            }
            break;
        }
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(rest);
    }
    let end = joined.find(". ").map_or(joined.len(), |at| at + 1);
    let sentence = &joined[..end];
    if sentence.chars().count() <= 160 {
        return sentence.to_owned();
    }
    let mut cut: String = sentence.chars().take(159).collect();
    cut.push('…');
    cut
}

/// The last row `node` has text on: a Rust line comment ends at the start
/// of the next row.
fn last_row(node: Node) -> usize {
    let end = node.end_position();
    if end.column == 0 && end.row > node.start_position().row {
        end.row - 1
    } else {
        end.row
    }
}

pub(crate) fn line_of(node: Node) -> u32 {
    u32::try_from(node.start_position().row + 1).unwrap_or(u32::MAX)
}

/// A file's bytes and its tree, for walks up and along the tree.
/// `Node::parent` and the sibling of a node walk down from the root each
/// time, so a walk from a node `d` levels deep by them takes `d` squared
/// steps, minutes in a chain of 20,000 calls; these read a table built on
/// the first walk. A node of another tree, as a macro's tokens parse into,
/// takes the walk from its root.
pub(crate) struct Code<'t> {
    bytes: &'t [u8],
    root: Node<'t>,
    /// By a node's id, its parent and its place among the parent's children.
    parents: OnceCell<HashMap<usize, (Node<'t>, u32)>>,
}

impl<'t> Code<'t> {
    pub(crate) fn new(root: Node<'t>, bytes: &'t [u8]) -> Self {
        Code {
            bytes,
            root,
            parents: OnceCell::new(),
        }
    }

    fn place(&self, node: Node<'t>) -> Option<(Node<'t>, u32)> {
        let parents = self.parents.get_or_init(|| parents(self.root));
        parents.get(&node.id()).copied()
    }

    /// The node `node` sits in.
    pub(crate) fn parent(&self, node: Node<'t>) -> Option<Node<'t>> {
        match self.place(node) {
            Some((parent, _)) => Some(parent),
            None if node == self.root => None,
            None => node.parent(),
        }
    }

    pub(crate) fn prev_sibling(&self, node: Node<'t>) -> Option<Node<'t>> {
        match self.place(node) {
            Some((parent, at)) => parent.child(at.checked_sub(1)?),
            None => node.prev_sibling(),
        }
    }

    pub(crate) fn prev_named_sibling(&self, node: Node<'t>) -> Option<Node<'t>> {
        match self.place(node) {
            Some((parent, at)) => (0..at)
                .rev()
                .filter_map(|i| parent.child(i))
                .find(Node::is_named),
            None => node.prev_named_sibling(),
        }
    }

    pub(crate) fn next_named_sibling(&self, node: Node<'t>) -> Option<Node<'t>> {
        match self.place(node) {
            Some((parent, at)) => (at + 1..parent.child_count())
                .filter_map(|i| parent.child(i))
                .find(Node::is_named),
            None => node.next_named_sibling(),
        }
    }
}

impl std::ops::Deref for Code<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.bytes
    }
}

/// Each node under `root` but `root`, by its id: its parent and its place
/// among the parent's children.
fn parents(root: Node<'_>) -> HashMap<usize, (Node<'_>, u32)> {
    let mut parents = HashMap::new();
    let mut walk = root.walk();
    let mut above: Vec<(Node, u32)> = vec![];
    loop {
        let node = walk.node();
        if walk.goto_first_child() {
            above.push((node, 0));
            parents.insert(walk.node().id(), (node, 0));
            continue;
        }
        loop {
            let Some((parent, at)) = above.last_mut() else {
                return parents;
            };
            if walk.goto_next_sibling() {
                *at += 1;
                parents.insert(walk.node().id(), (*parent, *at));
                break;
            }
            walk.goto_parent();
            above.pop();
        }
    }
}

/// The source text of `node`; empty if it is not UTF-8.
pub(crate) fn text<'s>(node: Node, source: &'s [u8]) -> &'s str {
    node.utf8_text(source).unwrap_or_default()
}

/// A value of the type `type_name` reads off the type node `ty`; `Unknown`
/// when there is no node or it names no type a method can be looked up on.
pub(crate) fn typed<'t>(
    ty: Option<Node<'t>>,
    source: &Code<'t>,
    type_name: fn(Node<'t>, &Code<'t>) -> Option<String>,
) -> Receiver {
    ty.and_then(|t| type_name(t, source))
        .map_or(Receiver::Unknown, Receiver::Typed)
}

/// A span that owns what sits inside it: a definition or a scope.
struct Span {
    start: usize,
    end: usize,
    name: String,
    /// Index into `defs`, or `None` for a scope.
    def: Option<usize>,
    owns_methods: bool,
}

fn facts<'t>(lang: Lang, hits: &[Hit<'t>], root: Node<'t>, source: &Code<'t>) -> FileFacts {
    let mut out = FileFacts::default();
    let spans = definitions(lang, hits, &mut out, source);
    uses(lang, hits, &spans, root, &mut out, source);
    out.calls.sort_by_key(|c| c.line);
    out.reads.sort_by_key(|c| c.line);
    out.relations.sort_by_key(|r| r.line);
    out.imports.sort_by_key(|i| i.line);
    out
}

/// Reads the definitions into `out` and gives the spans they cover, sorted
/// by start, the outer before the inner.
fn definitions<'t>(
    lang: Lang,
    hits: &[Hit<'t>],
    out: &mut FileFacts,
    source: &Code<'t>,
) -> Vec<Span> {
    let mut spans: Vec<Span> = vec![];
    // Definitions first, in the order they start, so owners come before
    // what they own.
    let mut defs: Vec<&Hit> = hits
        .iter()
        .filter(|h| h.category.starts_with("definition.") || h.category == "scope")
        .collect();
    defs.sort_by_key(|h| (h.node.start_byte(), std::cmp::Reverse(h.node.end_byte())));
    for hit in defs {
        let Some(name) = hit.captures.get("name") else {
            continue;
        };
        // A Python decorator's calls belong to what it decorates.
        let start = source
            .parent(hit.node)
            .filter(|p| p.kind() == "decorated_definition")
            .map_or(hit.node.start_byte(), |p| p.start_byte());
        let end = hit.node.end_byte();
        let parent = spans
            .iter()
            .rev()
            .find(|s| s.start <= start && end <= s.end && (s.start, s.end) != (start, end));
        if hit.category == "scope" {
            spans.push(Span {
                start,
                end,
                name: name.clone(),
                def: None,
                owns_methods: true,
            });
            continue;
        }
        let Some(mut kind) = DefKind::parse(&hit.category["definition.".len()..]) else {
            continue;
        };
        let owners = match hit.captures.get("owner") {
            Some(owner) => vec![owner.clone()],
            // A Lua function inside `function M.run()` sits in `M::run`.
            None if lang == Lang::Lua => parent.and_then(|p| p.def).map_or_else(Vec::new, |at| {
                let outer = &out.defs[at];
                let mut owners = outer.owners.clone();
                owners.push(outer.name.clone());
                owners
            }),
            None => chain(&spans, parent),
        };
        if kind == DefKind::Function && parent.is_some_and(|p| p.owns_methods) {
            kind = DefKind::Method;
        }
        let (mut returns, extends) = crate::receiver::signature(lang, hit.node, source);
        if matches!(returns.as_deref(), Some("self" | "static")) {
            returns = owners.last().cloned();
        }
        let (doc, summary) = doc_words(hit.node, source);
        out.defs.push(Def {
            name: name.clone(),
            kind,
            owners,
            line: hit
                .name_line
                .filter(|&l| l >= line_of(hit.node))
                .unwrap_or_else(|| line_of(hit.node)),
            returns,
            extends,
            block: (lang == Lang::Kotlin)
                .then(|| crate::receiver::kotlin::block(hit.node, source))
                .flatten(),
            params: (lang == Lang::Swift)
                .then(|| crate::receiver::swift::params(hit.node, source))
                .flatten(),
            private: hit.captures.contains_key("local"),
            doc,
            summary,
        });
        spans.push(Span {
            start,
            end,
            name: name.clone(),
            def: Some(out.defs.len() - 1),
            owns_methods: kind.is_type(),
        });
    }
    spans.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));
    spans
}

/// Reads the calls, the relations and the imports into `out`.
fn uses<'t>(
    lang: Lang,
    hits: &[Hit<'t>],
    spans: &[Span],
    root: Node<'t>,
    out: &mut FileFacts,
    source: &Code<'t>,
) {
    // The bytes of each call, in the order of `out.calls`.
    let mut call_bytes: Vec<(usize, usize)> = vec![];
    for hit in hits {
        let line = line_of(hit.node);
        let c = &hit.captures;
        match hit.category.as_str() {
            "reference.call" | "reference.read" => {
                let Some(name) = c.get("name") else { continue };
                let read = hit.category == "reference.read";
                if read && !is_read(hit.node, root, c.contains_key("qualifier"), source) {
                    continue;
                }
                let Some(token_value) = in_tokens(hit.node, c.contains_key("owner"), source) else {
                    continue;
                };
                let (start, end) = (hit.node.start_byte(), hit.node.end_byte());
                let from = spans
                    .iter()
                    .rev()
                    .find(|s| s.def.is_some() && s.start <= start && end <= s.end)
                    .and_then(|s| s.def);
                let qualifier = c
                    .get("qualifier")
                    .cloned()
                    .or_else(|| token_path(hit.node, source));
                if !read {
                    call_bytes.push((start, end));
                }
                let list = if read { &mut out.reads } else { &mut out.calls };
                list.push(Call {
                    name: name.clone(),
                    owner: c
                        .get("owner")
                        .or(qualifier.as_ref())
                        .map(|o| last_segment(o)),
                    qualifier,
                    member: c.contains_key("receiver") || token_value.is_some(),
                    receiver: token_value
                        .unwrap_or_else(|| crate::receiver::of(lang, hit.node, source)),
                    macro_call: hit.node.kind() == "macro_invocation",
                    from,
                    nesting: nesting(spans, &out.defs, start, end),
                    line,
                    labels: (lang == Lang::Swift)
                        .then(|| crate::receiver::swift::labels(hit.node, source))
                        .flatten(),
                });
            }
            "relation.implements" | "relation.inherits" => {
                let (Some(from), Some(to)) = (c.get("owner"), c.get("name")) else {
                    continue;
                };
                out.relations.push(Relation {
                    kind: if hit.category.ends_with("implements") {
                        RelationKind::Implements
                    } else {
                        RelationKind::Inherits
                    },
                    from: from.clone(),
                    to: to.clone(),
                    line,
                });
            }
            "namespace" => {
                if let Some(name) = c.get("name") {
                    out.namespaces.push(name.clone());
                }
            }
            "import" | "import.mod" | "import.run" => {
                let Some(path) = c.get("path") else { continue };
                let (start, end) = (hit.node.start_byte(), hit.node.end_byte());
                let from = (hit.category == "import.run")
                    .then(|| {
                        spans
                            .iter()
                            .rev()
                            .find(|s| s.def.is_some() && s.start <= start && end <= s.end)
                            .and_then(|s| s.def)
                    })
                    .flatten();
                // `#[path = "x.rs"] mod y;` names its file.
                let item = if lang == Lang::Rust && hit.category == "import.mod" {
                    rust_mod_path(hit.node, source)
                } else {
                    c.get("item").cloned()
                };
                out.imports.push(Import {
                    path: path.trim_matches(['"', '\'', '`']).to_owned(),
                    alias: c.get("alias").cloned(),
                    item,
                    module_decl: hit.category == "import.mod",
                    run: hit.category == "import.run",
                    from,
                    nesting: nesting(spans, &out.defs, start, end),
                    line,
                });
            }
            _ => {}
        }
    }
    settle(&mut out.calls, &call_bytes);
}

/// A call the query found in a macro's tokens, `name` at `node`: `None`
/// when it is no call to link, else the value it is made on, if any.
/// `x.f(` is matched as a bare `f(`: a call through `x`, which only a
/// variable declared with a type makes a link. `fn f(` there is a
/// definition a macro writes.
#[expect(
    clippy::option_option,
    reason = "no link, a call, or a call through a value"
)]
fn in_tokens<'t>(node: Node<'t>, has_owner: bool, source: &Code<'t>) -> Option<Option<Receiver>> {
    if source.parent(node).is_none_or(|p| p.kind() != "token_tree") {
        return Some(None);
    }
    let prev = source.prev_sibling(node);
    if prev.is_some_and(|p| (p.kind() == "." && !has_owner) || p.kind() == "fn") {
        return crate::receiver::rust_token_value(node, source).map(Some);
    }
    // `Vec::<u8>::new(`: a path the tokens don't spell as names is no bare
    // call, or it would land on whatever free `new` the tree defines.
    let unnamed = prev.filter(|p| p.kind() == "::").is_some_and(|sep| {
        source
            .prev_sibling(sep)
            .is_none_or(|n| !matches!(n.kind(), "identifier" | "self" | "super" | "crate"))
    });
    if unnamed {
        return None;
    }
    Some(None)
}

/// The file a `#[path = "…"]` attribute gives the `mod` item at `node`.
fn rust_mod_path<'t>(node: Node<'t>, source: &Code<'t>) -> Option<String> {
    let mut at = source.prev_named_sibling(node);
    while let Some(n) = at {
        match n.kind() {
            "attribute_item" => {
                let text = n.utf8_text(source).ok()?;
                let inner = text.trim_start_matches("#[").trim_end_matches(']').trim();
                if let Some(value) = inner.strip_prefix("path")
                    && let Some(value) = value.trim_start().strip_prefix('=')
                {
                    return Some(value.trim().trim_matches('"').to_owned());
                }
            }
            "line_comment" | "block_comment" => {}
            _ => return None,
        }
        at = source.prev_named_sibling(n);
    }
    None
}

/// The path before a name in a macro's tokens, `std::process` before `id`
/// in `std::process::id(`: the query sees only the segment next to it.
fn token_path<'t>(node: Node<'t>, source: &Code<'t>) -> Option<String> {
    if source.parent(node)?.kind() != "token_tree" {
        return None;
    }
    let mut segments = vec![];
    let mut at = source.prev_sibling(node);
    while let Some(sep) = at.filter(|n| n.kind() == "::") {
        let Some(seg) = source
            .prev_sibling(sep)
            .filter(|n| matches!(n.kind(), "identifier" | "self" | "super" | "crate"))
        else {
            break;
        };
        segments.push(seg);
        at = source.prev_sibling(seg);
    }
    let path: Vec<String> = segments
        .iter()
        .rev()
        .map(|n| n.utf8_text(source).unwrap_or_default().to_owned())
        .collect();
    (!path.is_empty()).then(|| path.join("::"))
}

/// Whether the name at `node` is read where it stands: not imported, not
/// the name a definition gives, not a segment of a longer path. `root` is
/// the root of `node`'s tree.
fn is_read<'t>(node: Node<'t>, root: Node<'t>, qualified: bool, source: &Code<'t>) -> bool {
    if let Some(parent) = source.parent(node) {
        if parent.child_by_field_name("name") == Some(node) && !qualified {
            return false;
        }
        if parent.kind() == "scoped_identifier" && !qualified {
            return false;
        }
        // The name an assignment gives, or one of a Python import
        if matches!(parent.kind(), "assignment" | "augmented_assignment")
            && parent.child_by_field_name("left") == Some(node)
        {
            return false;
        }
        if parent.kind() == "dotted_name" {
            return false;
        }
        // `NAME` of Python's `x.NAME`: the pattern with the owner reads it
        if parent.kind() == "attribute" && parent.child_by_field_name("attribute") == Some(node) {
            return false;
        }
    }
    // Down from the root: each `parent()` walks down from the root itself,
    // so climbing would take the square of the depth.
    let mut at = Some(root);
    while let Some(n) = at.filter(|&n| n != node) {
        if matches!(
            n.kind(),
            "use_declaration" | "import_declaration" | "import_statement" | "import_from_statement"
        ) {
            return false;
        }
        at = n.child_with_descendant(node);
    }
    true
}

/// How many inline module definitions hold the bytes `start..end`.
fn nesting(spans: &[Span], defs: &[Def], start: usize, end: usize) -> u32 {
    let n = spans
        .iter()
        .filter(|s| s.start <= start && end <= s.end)
        .filter(|s| s.def.is_some_and(|d| defs[d].kind == DefKind::Module))
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The owner names of a definition whose parent span is `parent`.
fn chain(spans: &[Span], parent: Option<&Span>) -> Vec<String> {
    let Some(parent) = parent else {
        return vec![];
    };
    let mut names: Vec<String> = spans
        .iter()
        .filter(|s| s.start <= parent.start && parent.end <= s.end)
        .map(|s| s.name.clone())
        .collect();
    names.dedup();
    names
}

/// `crate::store::Store` → `Store`; `self` stays `self`.
fn last_segment(path: &str) -> String {
    let path = path.split('<').next().unwrap_or(path);
    path.rsplit(['.', ':'])
        .find(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}

/// How deep a settled receiver may nest. Each level is at most two levels
/// of the parse cache's JSON, whose reader stops at 128; real code stays
/// far below it, except generated chains such as a `Debug` impl's hundred
/// `.field(…)` calls, whose types are not the tree's anyway.
const MAX_NESTING: usize = 48;

/// Replaces each pending receiver with the call it names, once that call's
/// own receiver is settled: `a.b().c().d()` settles `c` before `d`. A
/// pending call may sit under fields: `f().items[0].run()`. A receiver that
/// would nest deeper than `MAX_NESTING` is `Unknown`, and so is each call
/// made on it.
fn settle(calls: &mut [Call], bytes: &[(usize, usize)]) {
    let mut by_bytes = HashMap::with_capacity(bytes.len());
    for (at, b) in bytes.iter().enumerate() {
        by_bytes.entry(*b).or_insert(at);
    }
    let mut cut = vec![false; calls.len()];
    for _ in 0..16 {
        let mut changed = false;
        for i in 0..calls.len() {
            let Some((start, end)) = pending(&calls[i].receiver) else {
                continue;
            };
            match by_bytes.get(&(start, end)).copied() {
                Some(j) if j != i && pending(&calls[j].receiver).is_none() => {
                    let deep = depth(&calls[i].receiver) + 1 + depth(&calls[j].receiver);
                    if cut[j] || deep > MAX_NESTING {
                        calls[i].receiver = Receiver::Unknown;
                        cut[i] = true;
                    } else {
                        let done = Receiver::Result(Box::new(calls[j].clone()));
                        *innermost(&mut calls[i].receiver) = done;
                    }
                    changed = true;
                }
                Some(j) if j != i => {}
                _ => {
                    *innermost(&mut calls[i].receiver) = Receiver::Unknown;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    for call in calls {
        if pending(&call.receiver).is_some() {
            *innermost(&mut call.receiver) = Receiver::Unknown;
        }
    }
}

/// How many receivers and contexts nest in `receiver`.
fn depth(receiver: &Receiver) -> usize {
    let mut n = 0;
    let mut at = receiver;
    loop {
        at = match at {
            Receiver::Result(call) => &call.receiver,
            Receiver::Field(base, _) | Receiver::Block(base) => base,
            Receiver::Expected(context) => {
                let mut context = &**context;
                while let Context::Element(inner) = context {
                    n += 1;
                    context = inner;
                }
                match context {
                    Context::Argument(call, _) => {
                        n += 1;
                        call
                    }
                    _ => return n + 1,
                }
            }
            _ => return n,
        };
        n += 1;
    }
}

/// The call a receiver waits on, under any fields.
fn pending(receiver: &Receiver) -> Option<(usize, usize)> {
    match receiver {
        Receiver::Pending(start, end) => Some((*start, *end)),
        Receiver::Field(base, _) | Receiver::Block(base) => pending(base),
        Receiver::Expected(context) => match &**context {
            Context::Argument(call, _) => pending(call),
            Context::Element(inner) => pending(&Receiver::Expected(inner.clone())),
            Context::Type(..) => None,
        },
        _ => None,
    }
}

/// The receiver a context waits on.
fn innermost_context(context: &mut Context) -> &mut Receiver {
    match context {
        Context::Element(inner) => innermost_context(inner),
        Context::Argument(call, _) => innermost(call),
        Context::Type(..) => unreachable!("a type waits on no call"),
    }
}

/// The receiver under all the fields of `receiver`. Called only on one
/// that waits on a call.
fn innermost(receiver: &mut Receiver) -> &mut Receiver {
    match receiver {
        Receiver::Field(base, _) | Receiver::Block(base) => innermost(base),
        Receiver::Expected(context) => innermost_context(context),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::DefKind;
    use crate::lang::Lang;

    /// `Vec::<u8>::new(` in a macro is a call on a type the tokens can't
    /// name: taken bare, it lands on whatever free `new` the tree defines.
    #[test]
    fn a_call_after_generic_arguments_in_a_macro_is_no_bare_call() {
        let code = "fn f() { assert!(Vec::<u8>::new().is_empty()); g!(crate::util::h()); }";
        let facts = super::extract(Lang::Rust, code);
        let calls: Vec<(&str, Option<&str>)> = facts
            .calls
            .iter()
            .filter(|c| !c.macro_call && !c.member)
            .map(|c| (c.name.as_str(), c.qualifier.as_deref()))
            .collect();
        assert_eq!(calls, [("h", Some("crate::util"))]);
    }

    /// Every capture name this module and `ecma` read: the categories a hit
    /// is sorted by, then the parts a hit carries. Any other name in a
    /// query, a misspelled one included, is dropped without a word.
    const CAPTURES: &[&str] = &[
        "definition.<kind>",
        "scope",
        "reference.call",
        "reference.read",
        "relation.implements",
        "relation.inherits",
        "import",
        "import.mod",
        "import.run",
        "namespace",
        "name",
        "owner",
        "local",
        "qualifier",
        "receiver",
        "path",
        "alias",
        "item",
    ];

    /// The capture names in a query, outside its strings and comments,
    /// with those for predicates only (`@_x`) left out.
    fn captures(query: &str) -> Vec<String> {
        let mut found = vec![];
        let mut chars = query.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                ';' => while chars.next_if(|&c| c != '\n').is_some() {},
                '"' => {
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                chars.next();
                            }
                            '"' => break,
                            _ => {}
                        }
                    }
                }
                '@' => {
                    let mut name = String::new();
                    while let Some(c) =
                        chars.next_if(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
                    {
                        name.push(c);
                    }
                    if !name.starts_with('_') {
                        found.push(name);
                    }
                }
                _ => {}
            }
        }
        found
    }

    /// `definition.function` as `definition.<kind>`, the way `CAPTURES`
    /// and the README name it, when `DefKind` takes the kind.
    fn general(name: &str) -> Option<String> {
        match name.strip_prefix("definition.") {
            Some(kind) => DefKind::parse(kind).map(|_| "definition.<kind>".to_owned()),
            None => Some(name.to_owned()),
        }
    }

    #[test]
    fn every_capture_in_the_queries_is_one_the_program_reads() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("queries");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "scm"))
            .collect();
        files.sort();
        assert!(
            files.len() > 20,
            "{} queries in {}",
            files.len(),
            dir.display()
        );
        let mut used = BTreeSet::new();
        let mut unknown = vec![];
        for file in &files {
            let query = std::fs::read_to_string(file).unwrap();
            for name in captures(&query) {
                match general(&name).filter(|n| CAPTURES.contains(&n.as_str())) {
                    Some(known) => {
                        used.insert(known);
                    }
                    None => unknown.push(format!(
                        "@{name} in {}",
                        file.file_name().unwrap().to_string_lossy()
                    )),
                }
            }
        }
        assert!(
            unknown.is_empty(),
            "captures the program doesn't read: {unknown:?}"
        );
        let unused: Vec<&str> = CAPTURES
            .iter()
            .copied()
            .filter(|c| !used.contains(*c))
            .collect();
        assert!(unused.is_empty(), "read, but in no query: {unused:?}");
    }

    /// The list above is the code's: each name is written in it.
    #[test]
    fn every_capture_the_list_names_is_matched_in_the_code() {
        let extract = include_str!("extract.rs");
        let code = [
            extract.split("#[cfg(test)]").next().unwrap(),
            include_str!("ecma.rs"),
        ]
        .concat();
        for name in CAPTURES {
            let written = match name.strip_suffix("<kind>") {
                Some(prefix) => format!("\"{prefix}"),
                None => format!("\"{name}\""),
            };
            assert!(code.contains(&written), "{written} is not in the code");
        }
    }

    #[test]
    fn the_readme_of_the_queries_lists_the_captures_the_program_reads() {
        let readme = include_str!("../queries/README.md");
        let listed: BTreeSet<&str> = readme
            .split('`')
            .skip(1)
            .step_by(2)
            .filter_map(|quoted| quoted.strip_prefix('@'))
            .collect();
        let known: BTreeSet<&str> = CAPTURES.iter().copied().collect();
        assert_eq!(listed, known);
    }

    type Found = (
        String,
        usize,
        usize,
        usize,
        Vec<(String, String)>,
        Option<u32>,
    );

    fn found(lang: Lang, code: &str, layer: u32) -> Vec<Found> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&lang.grammar())
            .expect("the grammar loads");
        let tree = parser.parse(code, None).expect("the code parses");
        let hits = super::query_hits(lang.query(), tree.root_node(), code.as_bytes(), layer);
        super::dedupe(hits)
            .into_iter()
            .map(|h| {
                let captures = h.captures.into_iter().collect();
                let (start, end) = (h.node.start_byte(), h.node.end_byte());
                (h.category, start, end, h.pattern, captures, h.name_line)
            })
            .collect()
    }

    /// Passes over layers find what one pass finds, in every sample: even
    /// layers of one level, which cut every pattern at every level.
    #[test]
    fn layers_find_what_one_pass_finds() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples");
        let mut dirs = vec![samples];
        let mut checked = 0;
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).expect("the samples are read") {
                let path = entry.expect("the entry is read").path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                let name = path.to_string_lossy();
                let Some(lang) = Lang::of(&name) else {
                    continue;
                };
                let Ok(code) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let lang = lang.refined(&name, &code);
                let whole = found(lang, &code, u32::MAX);
                for layer in [1, 2, 3, 7] {
                    assert_eq!(
                        found(lang, &code, layer),
                        whole,
                        "{name} in layers of {layer}"
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 30, "only {checked} samples were checked");
    }
}
