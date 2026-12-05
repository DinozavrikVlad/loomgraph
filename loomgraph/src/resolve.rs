//! Turns the facts of every file into nodes and edges: finds the file an
//! import points to and the definition a call lands on.
//!
//! A call is linked only when one definition fits. The candidates are
//! narrowed in tiers: the qualifier (`store.save()`, `Self::new()`), a name
//! the file imports, then the same file, the files it imports, the same
//! directory and the whole tree. The first tier with any candidate decides:
//! one is a link, several are no link. A guess would put a false edge in
//! the graph, and an agent can't tell it from a true one.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use crate::doc::DocFacts;
use crate::extract::{Call, Context, DefKind, FileFacts, Import, Param, Receiver};
use crate::graph::{Edge, Node, Via};
use crate::lang::Lang;

pub struct Source {
    /// From the root, with `/`.
    pub path: String,
    pub lang: Option<Lang>,
    pub facts: FileFacts,
    /// `Some` for a Markdown document that was read.
    pub doc: Option<DocFacts>,
}

/// What an import points to.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    File(String),
    /// A Go package or a Terraform module: the directory, with a trailing `/`.
    Package(String),
    /// A C# namespace that files in the tree declare: `namespace:csharp:App.Util`.
    Namespace(String),
    /// Outside the tree: `module:<lang>:<name>`.
    External(String),
    /// Not found, or outside the tree and not worth a node: a standard
    /// library.
    #[default]
    Nowhere,
}

#[derive(Debug, Clone, Default)]
struct Binding {
    alias: Option<String>,
    /// The name looked up in the target; `None` when the alias names the
    /// target itself (a module, a package, a namespace).
    item: Option<String>,
    target: Target,
    line: u32,
    /// From a Rust `mod name;`: the target is part of the file, not a use.
    module_decl: bool,
    /// A script the file runs: its definitions stay out of reach.
    run: bool,
    /// For a run, the definition of the file it is run from.
    from: Option<usize>,
}

/// The type a context expects, and the file whose names write it.
struct Expect {
    file: usize,
    ty: String,
    /// The type of one value, where it is an array.
    item: Option<String>,
}

struct DefRef {
    file: usize,
    def: usize,
    id: String,
    /// What each overload returns and extends: overloads share one node.
    sigs: Vec<(Option<String>, Option<String>)>,
    /// The receiver of the closure an overload takes last, Kotlin.
    block: Option<String>,
    /// Each overload's parameters, Swift.
    params: Vec<Option<Vec<Param>>>,
}

pub fn resolve(sources: &[Source], manifests: &BTreeMap<String, String>) -> (Vec<Node>, Vec<Edge>) {
    let mut r = Resolver::new(sources, manifests);
    r.rust_parent = r.module_parents();
    // Each import resolved once: what it binds, and whether it names
    // something outside the tree.
    let per_import: Vec<Vec<Vec<Binding>>> = r
        .sources
        .iter()
        .map(|s| s.facts.imports.iter().map(|i| r.import(s, i)).collect())
        .collect();
    r.outside = r
        .sources
        .iter()
        .zip(&per_import)
        .map(|(s, found)| r.outside_names(s, found))
        .collect();
    r.bindings = per_import
        .into_iter()
        .map(|found| found.into_iter().flatten().collect())
        .collect();
    r.run()
}

struct Resolver<'a> {
    sources: &'a [Source],
    by_path: HashMap<&'a str, usize>,
    /// Each tail of a path, from one of its `/` on, and the one path that
    /// ends so; `None` when more than one does.
    by_tail: HashMap<&'a str, Option<&'a str>>,
    by_dir: BTreeMap<String, Vec<usize>>,
    defs: Vec<DefRef>,
    by_name: HashMap<&'a str, Vec<usize>>,
    /// Definition ids per file, by qualified name.
    local: Vec<HashMap<String, usize>>,
    /// Per file, the definition id of each of its `defs`, in their order.
    of_def: Vec<Vec<usize>>,
    rust_crates: BTreeMap<String, String>,
    /// Per file, its Rust package and the packages whose code it can call:
    /// its own and those it depends on, by directory. `None` outside any
    /// package.
    rust_reach: Vec<Option<Reach>>,
    /// The Rust file whose `mod` declares each module file.
    rust_parent: HashMap<usize, usize>,
    go_modules: Vec<(String, String)>,
    /// What each type name inherits from, by name, across the tree.
    parents: HashMap<&'a str, Vec<&'a str>>,
    /// The files that declare each C# namespace.
    namespaces: BTreeMap<String, Vec<usize>>,
    /// Dart packages by name: the directory of their `pubspec.yaml`.
    dart_packages: BTreeMap<String, String>,
    /// What each file's imports bind, by file.
    bindings: Vec<Vec<Binding>>,
    /// The names each file imports from outside the tree: `Writer` of
    /// `import java.io.Writer;`.
    outside: Vec<BTreeSet<String>>,
    /// The callable definitions of a name that the files of a language and
    /// Rust package reach, as `reachable` gives them.
    reachable: RefCell<HashMap<Reachable, Rc<[usize]>>>,
}

/// A calling file's language, its Rust package and the name it calls.
type Reachable = (Option<Lang>, Option<Rc<str>>, String);

/// The definitions of the tree as nodes, overloads in a file sharing one.
struct Tables<'a> {
    defs: Vec<DefRef>,
    by_name: HashMap<&'a str, Vec<usize>>,
    /// Per file, its nodes by qualified name.
    local: Vec<HashMap<String, usize>>,
    /// Per file, the node of each of its `defs`, in their order.
    of_def: Vec<Vec<usize>>,
}

fn index_defs(sources: &[Source]) -> Tables<'_> {
    let mut defs = vec![];
    let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut local = vec![];
    let mut of_def = vec![];
    for (fi, s) in sources.iter().enumerate() {
        let mut here = HashMap::new();
        let mut own = Vec::with_capacity(s.facts.defs.len());
        // A function named as a type of its file, Kotlin's `fun Cell(…)`
        // beside `class Cell`, is a node of its own: `Cell()`.
        let types: HashSet<String> = s
            .facts
            .defs
            .iter()
            .filter(|d| d.kind.is_type())
            .map(crate::extract::Def::qualified)
            .collect();
        for (di, d) in s.facts.defs.iter().enumerate() {
            let mut key = d.qualified();
            if d.kind == DefKind::Function && types.contains(&key) {
                key.push_str("()");
            }
            let sig = (d.returns.clone(), d.extends.clone());
            if let Some(&at) = here.get(&key) {
                let first: &mut DefRef = &mut defs[at];
                first.sigs.push(sig);
                first.params.push(d.params.clone());
                if first.block.is_none() {
                    first.block.clone_from(&d.block);
                }
                own.push(at);
                continue;
            }
            here.insert(key.clone(), defs.len());
            own.push(defs.len());
            by_name.entry(d.name.as_str()).or_default().push(defs.len());
            defs.push(DefRef {
                file: fi,
                def: di,
                id: format!("{}::{key}", s.path),
                sigs: vec![sig],
                block: d.block.clone(),
                params: vec![d.params.clone()],
            });
        }
        local.push(here);
        of_def.push(own);
    }
    Tables {
        defs,
        by_name,
        local,
        of_def,
    }
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// `a/./b/../c` → `a/c`; `None` when it climbs above the root.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = vec![];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

impl<'a> Resolver<'a> {
    fn new(sources: &'a [Source], manifests: &BTreeMap<String, String>) -> Self {
        let mut by_dir: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut by_path = HashMap::new();
        let mut by_tail: HashMap<&str, Option<&str>> = HashMap::new();
        for (i, s) in sources.iter().enumerate() {
            by_path.insert(s.path.as_str(), i);
            for (at, _) in s.path.match_indices('/') {
                by_tail
                    .entry(&s.path[at..])
                    .and_modify(|one| *one = None)
                    .or_insert(Some(s.path.as_str()));
            }
            by_dir
                .entry(dir_of(&s.path).to_owned())
                .or_default()
                .push(i);
        }
        let Tables {
            defs,
            by_name,
            local,
            of_def,
        } = index_defs(sources);
        let mut rust_crates = BTreeMap::new();
        let mut rust_deps: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut go_modules = vec![];
        let mut dart_packages = BTreeMap::new();
        let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut namespaces: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (fi, s) in sources.iter().enumerate() {
            for n in &s.facts.namespaces {
                namespaces.entry(n.clone()).or_default().push(fi);
            }
        }
        // An interface counts too: a method it declares and the type leaves
        // to a subtype is called as the interface's.
        for r in sources.iter().flat_map(|s| &s.facts.relations) {
            parents
                .entry(r.from.as_str())
                .or_default()
                .push(r.to.as_str());
        }
        for (path, text) in manifests {
            let dir = dir_of(path);
            if path.ends_with("Cargo.toml") {
                if let Some(name) = cargo_package_name(text) {
                    rust_crates.insert(name.replace('-', "_"), dir.to_owned());
                    rust_deps.insert(dir.to_owned(), cargo_dependencies(text));
                }
            } else if path.ends_with("pubspec.yaml") {
                if let Some(name) = text
                    .lines()
                    .find_map(|l| uncommented(l, " #").strip_prefix("name:"))
                {
                    dart_packages.insert(unquoted(name).to_owned(), dir.to_owned());
                }
            } else if let Some(module) = text
                .lines()
                .find_map(|l| uncommented(l.trim(), "//").strip_prefix("module "))
            {
                go_modules.push((unquoted(module).to_owned(), dir.to_owned()));
            }
        }
        // The longest module path first, so a nested module wins.
        go_modules.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.cmp(b)));
        let rust_reach = rust_reach(sources, &rust_crates, &rust_deps);
        Resolver {
            sources,
            by_path,
            by_tail,
            by_dir,
            defs,
            by_name,
            local,
            of_def,
            rust_crates,
            rust_reach,
            rust_parent: HashMap::new(),
            go_modules,
            dart_packages,
            namespaces,
            parents,
            bindings: vec![],
            outside: vec![],
            reachable: RefCell::default(),
        }
    }

    /// The one file whose path ends with `tail`, which starts with `/`.
    fn ending(&self, tail: &str) -> Option<String> {
        self.by_tail.get(tail).copied().flatten().map(str::to_owned)
    }

    fn exists(&self, path: &str) -> bool {
        self.by_path.contains_key(path)
    }

    fn def(&self, at: usize) -> &crate::extract::Def {
        let d = &self.defs[at];
        &self.sources[d.file].facts.defs[d.def]
    }

    /// Whether code in file `fi` can use the definition at `at`: a name
    /// shared across languages is not a link.
    /// A Rust package reaches only itself and what it depends on: a method
    /// of the same name in a package it can't use is not a link.
    fn reaches(&self, fi: usize, at: usize) -> bool {
        let to = self.defs[at].file;
        let same_lang = match (self.sources[fi].lang, self.sources[to].lang) {
            (Some(a), Some(b)) => a.reaches(b),
            _ => false,
        };
        same_lang
            && match (&self.rust_reach[fi], &self.rust_reach[to]) {
                (Some(from), Some(def)) => from.1.contains(&*def.0),
                _ => true,
            }
    }

    fn run(&self) -> (Vec<Node>, Vec<Edge>) {
        let mut nodes = vec![];
        let mut edges = vec![];
        self.definitions(&mut nodes, &mut edges);
        self.imports(&self.bindings, &mut nodes, &mut edges);
        self.uses(&self.bindings, &mut edges);
        self.documents(&mut nodes, &mut edges);
        (nodes, edges)
    }

    /// The names `s` imports from outside the tree, given what each of its
    /// imports binds.
    fn outside_names(&self, s: &Source, found: &[Vec<Binding>]) -> BTreeSet<String> {
        s.facts
            .imports
            .iter()
            .zip(found)
            .filter(|(_, bound)| {
                bound
                    .iter()
                    .all(|b| self.target_files(&b.target).is_empty())
            })
            .filter_map(|(i, _)| i.path.rsplit(['.', '\\', ':', '/']).find(|p| !p.is_empty()))
            .map(str::to_owned)
            .collect()
    }

    /// A node for each file and definition, and the `contains` edge from
    /// where each definition sits.
    fn definitions(&self, nodes: &mut Vec<Node>, edges: &mut Vec<Edge>) {
        for s in self.sources {
            nodes.push(Node {
                id: s.path.clone(),
                label: s.path.rsplit('/').next().unwrap_or(&s.path).to_owned(),
                kind: "file".to_owned(),
                file: s.path.clone(),
                line: 0,
                words: vec![],
            });
        }
        for (at, d) in self.defs.iter().enumerate() {
            let def = self.def(at);
            let path = &self.sources[d.file].path;
            nodes.push(Node {
                id: d.id.clone(),
                label: def.qualified(),
                kind: def.kind.name().to_owned(),
                file: path.clone(),
                line: def.line,
                words: def.doc.clone(),
            });
            let parent = self
                .owner_of(at)
                .map_or_else(|| path.clone(), |o| self.defs[o].id.clone());
            edges.push(Edge {
                source: parent,
                target: d.id.clone(),
                relation: "contains".to_owned(),
                file: path.clone(),
                line: def.line,
                via: None,
            });
        }
    }

    /// The edges of imports, and a node for each Go package and each module
    /// from outside that something imports.
    fn imports(&self, bindings: &[Vec<Binding>], nodes: &mut Vec<Node>, edges: &mut Vec<Edge>) {
        let mut packages = BTreeSet::new();
        let mut namespaces = BTreeSet::new();
        let mut external = BTreeSet::new();
        for (fi, s) in self.sources.iter().enumerate() {
            let mut seen = BTreeSet::new();
            for b in &bindings[fi] {
                let target = match &b.target {
                    Target::File(p) => p.clone(),
                    Target::Package(p) => {
                        packages.insert(p.clone());
                        p.clone()
                    }
                    Target::Namespace(n) => {
                        namespaces.insert(n.clone());
                        n.clone()
                    }
                    Target::External(m) => {
                        external.insert(m.clone());
                        m.clone()
                    }
                    Target::Nowhere => continue,
                };
                // A run from inside a definition starts at it.
                let source = b.from.map_or_else(
                    || s.path.clone(),
                    |d| self.defs[self.of_def[fi][d]].id.clone(),
                );
                if target == s.path || !seen.insert((source.clone(), target.clone())) {
                    continue;
                }
                edges.push(Edge {
                    source,
                    target,
                    relation: if b.module_decl {
                        "contains"
                    } else if b.run {
                        "runs"
                    } else {
                        "imports"
                    }
                    .to_owned(),
                    file: s.path.clone(),
                    line: b.line,
                    via: None,
                });
            }
        }
        for p in &packages {
            let dir = p.trim_end_matches('/');
            nodes.push(Node {
                id: p.clone(),
                label: dir.rsplit('/').next().unwrap_or(dir).to_owned(),
                kind: "package".to_owned(),
                file: String::new(),
                line: 0,
                words: vec![],
            });
            for &f in self.by_dir.get(dir).into_iter().flatten() {
                if self.sources[f].lang == Some(Lang::Go) {
                    edges.push(Edge {
                        source: p.clone(),
                        target: self.sources[f].path.clone(),
                        relation: "contains".to_owned(),
                        file: String::new(),
                        line: 0,
                        via: None,
                    });
                }
            }
        }
        for id in &namespaces {
            let name = id.splitn(3, ':').nth(2).unwrap_or(id);
            nodes.push(Node {
                id: id.clone(),
                label: name.to_owned(),
                kind: "package".to_owned(),
                file: String::new(),
                line: 0,
                words: vec![],
            });
            for &f in self.namespaces.get(name).into_iter().flatten() {
                edges.push(Edge {
                    source: id.clone(),
                    target: self.sources[f].path.clone(),
                    relation: "contains".to_owned(),
                    file: String::new(),
                    line: 0,
                    via: None,
                });
            }
        }
        for m in &external {
            nodes.push(Node {
                id: m.clone(),
                label: m.splitn(3, ':').nth(2).unwrap_or(m).to_owned(),
                kind: "module".to_owned(),
                file: String::new(),
                line: 0,
                words: vec![],
            });
        }
    }

    /// The edges of calls and of type relations.
    fn uses(&self, bindings: &[Vec<Binding>], edges: &mut Vec<Edge>) {
        for (fi, s) in self.sources.iter().enumerate() {
            let imported = self.imported_files(&bindings[fi]);
            for call in &s.facts.calls {
                let Some((target, via)) = self.call(fi, call, &bindings[fi], &imported) else {
                    continue;
                };
                let source = self.source_of(fi, call);
                if source == self.defs[target].id {
                    continue;
                }
                edges.push(Edge {
                    source,
                    target: self.defs[target].id.clone(),
                    relation: "calls".to_owned(),
                    file: s.path.clone(),
                    line: call.line,
                    via: Some(via),
                });
            }
            for read in &s.facts.reads {
                let Some((target, via)) = self.read(fi, read, &bindings[fi], &imported) else {
                    continue;
                };
                let source = self.source_of(fi, read);
                if source != self.defs[target].id {
                    edges.push(Edge {
                        source,
                        target: self.defs[target].id.clone(),
                        relation: "references".to_owned(),
                        file: s.path.clone(),
                        line: read.line,
                        via: Some(via),
                    });
                }
            }
            for rel in &s.facts.relations {
                let named = |name: &str| match s.lang {
                    Some(Lang::Elixir) => self.elixir_named(fi, name, &imported),
                    _ => self.type_named(fi, name, &bindings[fi], &imported),
                };
                let (from, to) = (named(&rel.from), named(&rel.to));
                if let (Some((from, _)), Some((to, via))) = (from, to) {
                    edges.push(Edge {
                        source: self.defs[from].id.clone(),
                        target: self.defs[to].id.clone(),
                        relation: rel.kind.name().to_owned(),
                        file: s.path.clone(),
                        line: rel.line,
                        via: Some(via),
                    });
                }
            }
        }
    }

    /// The node a call or a read comes from: the definition it sits in, or
    /// the file.
    fn source_of(&self, fi: usize, call: &Call) -> String {
        call.from.map_or_else(
            || self.sources[fi].path.clone(),
            |d| self.defs[self.of_def[fi][d]].id.clone(),
        )
    }

    /// The type that `self` or `Self` names where `call` sits: in a Kotlin
    /// extension function, `fun Table.render()`, the type it extends.
    fn own_type(&self, fi: usize, call: &Call) -> Option<String> {
        call.from.and_then(|d| {
            let def = &self.sources[fi].facts.defs[d];
            if def.kind.is_type() {
                Some(def.name.clone())
            } else if self.sources[fi].lang == Some(Lang::Kotlin) && def.extends.is_some() {
                def.extends.clone()
            } else {
                def.owners.last().cloned()
            }
        })
    }

    /// The constant a read lands on. Like a call, but a bare name is never
    /// looked up across the tree: in Go a local can carry the same name.
    fn read(
        &self,
        fi: usize,
        read: &Call,
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, Via)> {
        let placed = |found: Option<usize>| found.map(|c| (c, self.place(fi, c, imported)));
        if self.sources[fi].lang == Some(Lang::Hcl) {
            return self.hcl_read(fi, read);
        }
        // A SQL statement reads tables and views.
        let sql = self.sources[fi].lang == Some(Lang::Sql);
        let constant = |c: &usize| {
            let kind = self.def(*c).kind;
            (matches!(kind, DefKind::Constant | DefKind::Class) || (sql && kind.is_type()))
                && self.reaches(fi, *c)
        };
        let named = |name: &str| -> Vec<usize> {
            self.by_name
                .get(name)
                .into_iter()
                .flatten()
                .copied()
                .filter(constant)
                .collect()
        };
        // A CSS class or custom property is global to the page.
        if read.name.starts_with('.') || read.name.starts_with("--") {
            return placed(self.tiers(fi, &named(&read.name), imported));
        }
        let Some(owner) = &read.owner else {
            if let Some(b) = bindings
                .iter()
                .find(|b| b.alias.as_deref() == Some(&read.name))
            {
                let files = self.target_files(&b.target);
                let item = b.item.as_deref().unwrap_or(&read.name);
                let found: Vec<usize> = named(item)
                    .into_iter()
                    .filter(|&c| files.contains(&self.defs[c].file))
                    .collect();
                return self.imported_one(&found).map(|c| (c, Via::Import));
            }
            if sql {
                return placed(self.tiers(fi, &named(&read.name), imported));
            }
            let lang = self.sources[fi].lang;
            if lang.is_some_and(Lang::reads_in_file) {
                // Only the file's own: what it takes from another file it
                // imports by name, and that was looked up above.
                let in_file: Vec<usize> = named(&read.name)
                    .into_iter()
                    .filter(|&c| self.defs[c].file == fi && self.def(c).owners.is_empty())
                    .collect();
                return one(&in_file).map(|c| (c, Via::File));
            }
            if lang != Some(Lang::Rust) {
                return None;
            }
            let top: Vec<usize> = named(&read.name)
                .into_iter()
                .filter(|&c| self.def(c).owners.is_empty())
                .collect();
            let in_file: Vec<usize> = top
                .iter()
                .copied()
                .filter(|&c| self.defs[c].file == fi)
                .collect();
            if !in_file.is_empty() {
                return one(&in_file).map(|c| (c, Via::File));
            }
            let in_imports: Vec<usize> = top
                .into_iter()
                .filter(|&c| imported.contains(&self.defs[c].file))
                .collect();
            return one(&in_imports).map(|c| (c, Via::ImportedFile));
        };
        let all = named(&read.name);
        if all.is_empty() {
            return None;
        }
        if self.sources[fi].lang == Some(Lang::Rust)
            && let Through::Module(found) = self.rust_path_call(fi, read, bindings, &all)
        {
            return found.map(|c| (c, Via::Path));
        }
        let (owner, via) = match owner.as_str() {
            "self" | "Self" | "cls" => (self.own_type(fi, read)?, Via::Type),
            o => (o.to_owned(), Via::Path),
        };
        if let Some(b) = bindings
            .iter()
            .find(|b| b.item.is_none() && b.alias.as_deref() == Some(&owner))
        {
            let files = self.target_files(&b.target);
            let found: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| files.contains(&self.defs[c].file) && self.def(c).owners.is_empty())
                .collect();
            return one(&found).map(|c| (c, Via::Path));
        }
        let of_type: Vec<usize> = all
            .into_iter()
            .filter(|&c| self.def(c).owners.last() == Some(&owner))
            .collect();
        if of_type.is_empty() {
            return None;
        }
        self.tiers(fi, &of_type, imported).map(|c| (c, via))
    }

    /// The one constant a name imported from a file lands on. Python's
    /// `GUEST = Kind.GUEST` gives the file two: the module's is the one an
    /// import names, not the class's.
    fn imported_one(&self, found: &[usize]) -> Option<usize> {
        one(found).or_else(|| {
            let top: Vec<usize> = found
                .iter()
                .copied()
                .filter(|&c| self.def(c).owners.is_empty())
                .collect();
            one(&top)
        })
    }

    /// The definition a definition belongs to: the one its owner names, in
    /// the same file first, then in the same directory (a Go method whose
    /// type sits in a sibling file), then anywhere if only one fits.
    fn owner_of(&self, at: usize) -> Option<usize> {
        let d = &self.defs[at];
        let def = self.def(at);
        if def.owners.is_empty() {
            return None;
        }
        if let Some(&o) = self.local[d.file].get(&def.owners.join("::")) {
            return Some(o);
        }
        let name = def.owners.last()?;
        let types: Vec<usize> = self
            .by_name
            .get(name.as_str())?
            .iter()
            .copied()
            .filter(|&c| self.def(c).kind.is_type() && self.reaches(d.file, c))
            .collect();
        let dir = dir_of(&self.sources[d.file].path);
        let same_dir: Vec<usize> = types
            .iter()
            .copied()
            .filter(|&c| dir_of(&self.sources[self.defs[c].file].path) == dir)
            .collect();
        match (same_dir.as_slice(), types.as_slice()) {
            ([one], _) | ([], [one]) => Some(*one),
            _ => None,
        }
    }

    fn imported_files(&self, bindings: &[Binding]) -> BTreeSet<usize> {
        bindings
            .iter()
            .filter(|b| !b.run)
            .flat_map(|b| self.target_files(&b.target))
            .collect()
    }

    fn target_files(&self, target: &Target) -> Vec<usize> {
        match target {
            Target::File(p) => {
                let Some(&f) = self.by_path.get(p.as_str()) else {
                    return vec![];
                };
                let mut files = vec![f];
                // A Dart library's `part` files share its names.
                if self.sources[f].lang == Some(Lang::Dart) {
                    files.extend(
                        self.bindings
                            .get(f)
                            .into_iter()
                            .flatten()
                            .filter(|b| b.module_decl)
                            .filter_map(|b| match &b.target {
                                Target::File(p) => self.by_path.get(p.as_str()).copied(),
                                _ => None,
                            }),
                    );
                }
                files
            }
            Target::Package(p) => self
                .by_dir
                .get(p.trim_end_matches('/'))
                .cloned()
                .unwrap_or_default(),
            Target::Namespace(id) => {
                let name = id.splitn(3, ':').nth(2).unwrap_or(id);
                self.namespaces.get(name).cloned().unwrap_or_default()
            }
            Target::External(_) | Target::Nowhere => vec![],
        }
    }

    /// The definition a call lands on, and what decided it.
    fn call(
        &self,
        fi: usize,
        call: &Call,
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, Via)> {
        let typed = |found: Option<usize>| found.map(|c| (c, Via::Type));
        let placed = |found: Option<usize>| found.map(|c| (c, self.place(fi, c, imported)));
        let all: Vec<usize> = self
            .reachable(fi, &call.name)
            .iter()
            .copied()
            .filter(|&c| self.may_call(fi, call, c))
            .collect();
        match self.sources[fi].lang {
            Some(Lang::Lua) => return self.lua_call(fi, call, &all, bindings, imported),
            Some(Lang::Elixir) => return self.elixir_call(fi, call, &all),
            _ => {}
        }
        if let Some(decided) = self.by_receiver(fi, call, &all, bindings, imported) {
            return decided;
        }
        if let Through::Module(found) = self.delegated(fi, call, imported) {
            return typed(found);
        }
        let rust = self.sources[fi].lang == Some(Lang::Rust);
        if rust && let Through::Module(found) = self.rust_path_call(fi, call, bindings, &all) {
            return found.map(|c| (c, Via::Path));
        }
        let mut member = call.member;
        if let Some(owner) = &call.owner {
            let own = matches!(owner.as_str(), "self" | "Self" | "this" | "cls" | "static");
            let owner = if own {
                self.own_type(fi, call)
            } else {
                Some(owner.clone())
            };
            if let Some(owner) = owner {
                if own && let Through::Module(found) = self.inherited(fi, &owner, &all, imported) {
                    return typed(found);
                }
                if let Through::Module(found) =
                    self.through(fi, call, &owner, bindings, &all, imported)
                {
                    return found.map(|c| (c, Via::Path));
                }
            }
            // A value, not a type: `user.save()`.
            member = true;
        }
        if !member
            && call.owner.is_none()
            && let Through::Module(found) = self.in_scope(fi, call, &all, imported)
        {
            return typed(found);
        }
        let fits: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&c| (self.def(c).kind == DefKind::Method) == member)
            .collect();
        let fits = self.class_or_factory(fi, call, fits);
        if !member {
            for b in bindings
                .iter()
                .filter(|b| b.alias.as_deref() == Some(&call.name))
            {
                let files = self.target_files(&b.target);
                if files.is_empty() {
                    // Imported from outside the tree.
                    return None;
                }
                let Some(item) = &b.item else { continue };
                let reexports = rust || self.sources[fi].lang == Some(Lang::Python);
                let found: Vec<usize> = if reexports {
                    self.reexported(&files, item, 3)
                        .into_iter()
                        .filter(|&c| self.def(c).kind.callable())
                        .collect()
                } else {
                    self.by_name
                        .get(item.as_str())?
                        .iter()
                        .copied()
                        .filter(|&c| {
                            files.contains(&self.defs[c].file) && self.def(c).kind.callable()
                        })
                        .collect()
                };
                return one(&self.class_or_factory(fi, call, found)).map(|c| (c, Via::Import));
            }
            if call.owner.is_none()
                && let Through::Module(found) = self.bare(fi, &fits, imported)
            {
                return placed(found);
            }
            if fits.is_empty()
                && call.owner.is_none()
                && let Through::Module(found) = self.outside_extension(fi, call, &all, imported)
            {
                return placed(found);
            }
        }
        placed(self.tiers(fi, &fits, imported))
    }

    /// The callable definitions named `name` that file `fi` reaches, in the
    /// order of `by_name`. Kept per language and Rust package, which alone
    /// decide what a file reaches: a common name such as `new` is weighed
    /// once per package, not once per call.
    fn reachable(&self, fi: usize, name: &str) -> Rc<[usize]> {
        let key = (
            self.sources[fi].lang,
            self.rust_reach[fi].as_ref().map(|r| r.0.clone()),
            name.to_owned(),
        );
        if let Some(found) = self.reachable.borrow().get(&key) {
            return found.clone();
        }
        let found: Rc<[usize]> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&c| self.def(c).kind.callable() && self.reaches(fi, c))
            .collect();
        self.reachable.borrow_mut().insert(key, found.clone());
        found
    }

    /// Whether `call` can land on the definition at `c`, one `reachable`
    /// gives, at all, before its name is weighed.
    fn may_call(&self, fi: usize, call: &Call, c: usize) -> bool {
        self.takes(c, call)
            && self.in_sight(fi, call, c)
            // A Rust macro and a function share no calls: `write!` is not `write()`.
            && (self.sources[fi].lang != Some(Lang::Rust)
                || call.macro_call == (self.def(c).kind == DefKind::Macro))
    }

    /// Whether `call` can see the definition at `at`: a function defined
    /// inside another function is seen only from inside that one, in the
    /// languages that keep their local functions, and a script's function
    /// or a private one only in its file.
    fn in_sight(&self, fi: usize, call: &Call, at: usize) -> bool {
        let d = &self.defs[at];
        let lang = self.sources[d.file].lang;
        let def = self.def(at);
        if def.private && d.file != fi {
            return false;
        }
        if lang.is_some_and(Lang::script_functions)
            && def.kind == DefKind::Function
            && def.owners.is_empty()
        {
            return d.file == fi;
        }
        if !lang.is_some_and(Lang::local_functions) {
            return true;
        }
        let owners = &def.owners;
        let outer = (1..=owners.len())
            .map(|k| owners[..k].join("::"))
            .find(|scope| {
                self.local[d.file].get(scope).is_some_and(|&o| {
                    matches!(self.def(o).kind, DefKind::Function | DefKind::Method)
                })
            });
        let Some(outer) = outer else {
            return true;
        };
        d.file == fi
            && call.from.is_some_and(|f| {
                let from = self.sources[fi].facts.defs[f].qualified();
                from == outer || from.starts_with(&format!("{outer}::"))
            })
    }

    /// A Lua call. `f()` lands on a function outside any table: the file's,
    /// then a global one of a file it requires, of its folder, of the tree.
    /// `T.f()` and `T:f()` land on a function of table `T`: the file's own,
    /// the module a `require` binds to `T`, or a global table's. A call
    /// through any other value is not followed: Lua declares no types.
    fn lua_call(
        &self,
        fi: usize,
        call: &Call,
        all: &[usize],
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, Via)> {
        let of_table = |table: &str| -> Vec<usize> {
            all.iter()
                .copied()
                .filter(|&c| matches!(self.def(c).owners.as_slice(), [t] if t == table))
                .filter(|&c| self.in_table(c))
                .collect()
        };
        let Some(owner) = &call.owner else {
            if call.member || call.receiver == Receiver::Unknown {
                return None;
            }
            let fits: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| self.def(c).kind == DefKind::Function && !self.in_table(c))
                .collect();
            return self
                .tiers(fi, &fits, imported)
                .map(|c| (c, self.place(fi, c, imported)));
        };
        if owner == "self" {
            let own = self.own_type(fi, call)?;
            let found: Vec<usize> = of_table(&own)
                .into_iter()
                .filter(|&c| self.defs[c].file == fi)
                .collect();
            return one(&found).map(|c| (c, Via::Type));
        }
        let own: Vec<usize> = of_table(owner)
            .into_iter()
            .filter(|&c| self.defs[c].file == fi)
            .collect();
        if !own.is_empty() {
            return one(&own).map(|c| (c, Via::Path));
        }
        if call.receiver == Receiver::Unknown {
            return None;
        }
        if let Some(b) = bindings
            .iter()
            .find(|b| b.item.is_none() && b.alias.as_deref() == Some(owner))
        {
            let files = self.target_files(&b.target);
            let found: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| {
                    let file = self.defs[c].file;
                    let exports = self.sources[file].facts.exports.as_ref();
                    files.contains(&file)
                        && match self.def(c).owners.as_slice() {
                            [] => true,
                            [table] => exports == Some(table),
                            _ => false,
                        }
                })
                .collect();
            return one(&found).map(|c| (c, Via::Path));
        }
        self.tiers(fi, &of_table(owner), imported)
            .map(|c| (c, self.place(fi, c, imported)))
    }

    /// An Elixir call. `f()` lands on a function of the module it is in,
    /// then of a module the file imports; `Mod.f()` on a public function of
    /// `Mod`, read through the file's `alias`es and the modules nested in
    /// it, and `__MODULE__.f()` on one of its own module. A call through a
    /// variable is not followed.
    fn elixir_call(&self, fi: usize, call: &Call, all: &[usize]) -> Option<(usize, Via)> {
        if call.receiver == Receiver::Unknown {
            return None;
        }
        let functions = |module: &str, private: bool| -> Vec<usize> {
            all.iter()
                .copied()
                .filter(|&c| {
                    let d = self.def(c);
                    matches!(d.kind, DefKind::Function | DefKind::Method)
                        && d.owners.join(".") == module
                        && (private || !d.private)
                })
                .collect()
        };
        let here = call.from.map_or_else(String::new, |d| {
            let def = &self.sources[fi].facts.defs[d];
            let mut module = def.owners.clone();
            if matches!(def.kind, DefKind::Module | DefKind::Interface) {
                module.push(def.name.clone());
            }
            module.join(".")
        });
        let own = || -> Vec<usize> {
            functions(&here, true)
                .into_iter()
                .filter(|&c| self.defs[c].file == fi)
                .collect()
        };
        match (&call.qualifier, call.owner.as_deref()) {
            (None, None) => {
                let found = own();
                if !found.is_empty() {
                    return one(&found).map(|c| (c, Via::File));
                }
                let found: Vec<usize> = self.sources[fi]
                    .facts
                    .imports
                    .iter()
                    .filter(|i| match &i.item {
                        Some(item) => *item == call.name,
                        None => i.alias.is_none(),
                    })
                    .flat_map(|i| functions(&i.path, false))
                    .collect();
                one(&found).map(|c| (c, Via::Import))
            }
            (None, Some("__MODULE__")) => one(&own()).map(|c| (c, Via::Type)),
            (Some(written), _) => {
                let module = self.elixir_module(fi, written);
                one(&functions(&module, module == here)).map(|c| (c, Via::Path))
            }
            _ => None,
        }
    }

    /// The module or protocol `written` names in file `fi`.
    fn elixir_named(
        &self,
        fi: usize,
        written: &str,
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, Via)> {
        let full = self.elixir_module(fi, written);
        let last = full.rsplit('.').next().unwrap_or(&full);
        let found: BTreeSet<usize> = [full.as_str(), last]
            .iter()
            .filter_map(|n| self.by_name.get(*n))
            .flatten()
            .copied()
            .filter(|&c| {
                let d = self.def(c);
                matches!(d.kind, DefKind::Module | DefKind::Interface)
                    && self.reaches(fi, c)
                    && module_name(d) == full
            })
            .collect();
        one(&found.into_iter().collect::<Vec<_>>()).map(|c| (c, self.place(fi, c, imported)))
    }

    /// The module `written` names in file `fi`: its first part read
    /// through an `alias` or a module nested in the file, `Inner` of
    /// `defmodule Inner` inside `App.Runner` being `App.Runner.Inner`.
    fn elixir_module(&self, fi: usize, written: &str) -> String {
        let (first, rest) = written
            .split_once('.')
            .map_or((written, None), |(f, r)| (f, Some(r)));
        let facts = &self.sources[fi].facts;
        let aliased = facts
            .imports
            .iter()
            .find(|i| i.item.is_none() && i.alias.as_deref() == Some(first))
            .map(|i| i.path.clone());
        let nested = || {
            facts
                .defs
                .iter()
                .find(|d| d.kind == DefKind::Module && !d.owners.is_empty() && d.name == first)
                .map(|d| format!("{}.{first}", d.owners.join(".")))
        };
        match aliased.or_else(nested) {
            Some(full) => rest.map_or_else(|| full.clone(), |r| format!("{full}.{r}")),
            None => written.to_owned(),
        }
    }

    /// Whether the Lua definition at `c` is a function of a table, not one
    /// nested in another function.
    fn in_table(&self, c: usize) -> bool {
        let owners = &self.def(c).owners;
        !owners.is_empty()
            && self.local[self.defs[c].file]
                .get(&owners.join("::"))
                .is_some_and(|&o| self.def(o).kind.is_type())
    }

    /// Whether some overload of `c` takes the argument labels of a Swift
    /// call, which are part of the name: `xs.append(y)` is not
    /// `append(optional:)`. Labels not known on either side fit.
    fn takes(&self, c: usize, call: &Call) -> bool {
        let Some(labels) = &call.labels else {
            return true;
        };
        self.defs[c]
            .params
            .iter()
            .any(|p| p.as_ref().is_none_or(|p| fits(p, labels)))
    }

    /// Swift's `self.init(…)` and `Self(…)`, which an initializer or a
    /// static method of the type calls: the graph counts an initializer as
    /// its type, as it does `Foo(…)`.
    fn delegated(&self, fi: usize, call: &Call, imported: &BTreeSet<usize>) -> Through {
        let init = call.name == "init" && matches!(call.owner.as_deref(), Some("self" | "Self"));
        let own = call.name == "Self" && call.owner.is_none();
        if self.sources[fi].lang != Some(Lang::Swift) || !(init || own) {
            return Through::Other;
        }
        let types: Vec<usize> = self
            .own_type(fi, call)
            .and_then(|own| self.by_name.get(own.as_str()))
            .into_iter()
            .flatten()
            .copied()
            .filter(|&c| self.def(c).kind.is_type())
            .collect();
        Through::Module(self.tiers(fi, &types, imported))
    }

    /// A bare name no function of the tree has, in a Swift type that
    /// inherits from outside the tree: a method an extension adds to an
    /// outside type, as `assertSnapshot()` of `extension XCTest` called in
    /// a subclass of `XCTestCase`. Which outside type inherits which is not
    /// known here.
    fn outside_extension(
        &self,
        fi: usize,
        call: &Call,
        all: &[usize],
        imported: &BTreeSet<usize>,
    ) -> Through {
        let Some(own) = self.own_type(fi, call) else {
            return Through::Other;
        };
        if self.sources[fi].lang != Some(Lang::Swift)
            || !self
                .lineage(&own)
                .iter()
                .flatten()
                .any(|t| self.outside_type(t))
        {
            return Through::Other;
        }
        let found = self.outside_methods(None, all);
        if found.is_empty() {
            return Through::Other;
        }
        Through::Module(self.tiers(fi, &found, imported))
    }

    /// A bare name where `this` is implicit: a method of the caller's type
    /// or one it inherits, else one defined in a type around the call, the
    /// innermost first: in `Math.Add`, `format()` is a static method of
    /// `Math` and `A()` a type nested in it. Ruby looks a bare name up on
    /// `self` only.
    fn in_scope(
        &self,
        fi: usize,
        call: &Call,
        all: &[usize],
        imported: &BTreeSet<usize>,
    ) -> Through {
        let lang = self.sources[fi].lang;
        if !lang.is_some_and(Lang::implicit_this) {
            return Through::Other;
        }
        if let Some(own) = self.own_type(fi, call)
            && let Through::Module(found) = self.inherited(fi, &own, all, imported)
        {
            return Through::Module(found);
        }
        let (Some(from), false) = (call.from, lang == Some(Lang::Ruby)) else {
            return Through::Other;
        };
        let def = &self.sources[fi].facts.defs[from];
        let mut around = def.owners.clone();
        if def.kind.is_type() {
            around.push(def.name.clone());
        }
        (1..=around.len())
            .rev()
            .find_map(|depth| {
                let scope = &around[..depth];
                let found: Vec<usize> = all
                    .iter()
                    .copied()
                    .filter(|&c| self.def(c).owners.as_slice() == scope)
                    .collect();
                (!found.is_empty()).then(|| self.tiers(fi, &found, imported))
            })
            .map_or(Through::Other, Through::Module)
    }

    /// Kotlin's `Cell(…)` where both `class Cell` and a factory `fun Cell(…)`
    /// fit: inside the class it is the constructor, elsewhere the factory.
    /// A factory beside its class is there because the constructor is
    /// private or does less, so code outside the class calls the factory.
    fn class_or_factory(&self, fi: usize, call: &Call, found: Vec<usize>) -> Vec<usize> {
        let is_type = |c: &usize| self.def(*c).kind.is_type();
        if self.sources[fi].lang != Some(Lang::Kotlin)
            || !found.iter().any(is_type)
            || !found.iter().any(|&c| self.def(c).kind == DefKind::Function)
        {
            return found;
        }
        let inside = call.from.is_some_and(|d| {
            let from = &self.sources[fi].facts.defs[d];
            (from.kind.is_type() && from.name == call.name) || from.owners.contains(&call.name)
        });
        found.into_iter().filter(|c| is_type(c) == inside).collect()
    }

    /// A bare name is the file's own, an import's or, in Go, its package's:
    /// never a name defined elsewhere in the tree; in Zig only the file's.
    /// `Other` for a language that looks further.
    fn bare(&self, fi: usize, fits: &[usize], imported: &BTreeSet<usize>) -> Through {
        let Some(lang) = self.sources[fi].lang.filter(|l| {
            matches!(
                l,
                Lang::Go
                    | Lang::Python
                    | Lang::TypeScript
                    | Lang::Tsx
                    | Lang::JavaScript
                    | Lang::Zig
            )
        }) else {
            return Through::Other;
        };
        let dir = dir_of(&self.sources[fi].path);
        let seen: Vec<usize> = fits
            .iter()
            .copied()
            .filter(|&c| {
                let file = self.defs[c].file;
                file == fi
                    || match lang {
                        Lang::Go => dir_of(&self.sources[file].path) == dir,
                        Lang::Zig => false,
                        _ => imported.contains(&file),
                    }
            })
            .collect();
        Through::Module(self.tiers(fi, &seen, imported))
    }

    /// A call whose qualifier is written out: an import alias, a type, or
    /// else a value (`Through::Other`).
    fn through(
        &self,
        fi: usize,
        call: &Call,
        owner: &str,
        bindings: &[Binding],
        all: &[usize],
        imported: &BTreeSet<usize>,
    ) -> Through {
        if let Some(b) = bindings
            .iter()
            .find(|b| b.item.is_none() && b.alias.as_deref() == Some(owner))
        {
            let files = self.target_files(&b.target);
            let mut found: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| files.contains(&self.defs[c].file))
                .filter(|&c| self.def(c).owners.is_empty())
                .collect();
            // `click.echo()`: a package's `__init__.py` imports it.
            if found.is_empty() && self.sources[fi].lang == Some(Lang::Python) {
                found = self
                    .reexported(&files, &call.name, 3)
                    .into_iter()
                    .filter(|&c| self.def(c).kind.callable())
                    .collect();
            }
            return Through::Module(one(&found));
        }
        // `const Helper = @import("helper.zig").Helper;` then `Helper.init()`.
        if self.sources[fi].lang == Some(Lang::Zig)
            && let Some(b) = bindings
                .iter()
                .find(|b| b.item.is_some() && b.alias.as_deref() == Some(owner))
        {
            let files = self.target_files(&b.target);
            let item = b.item.as_deref().unwrap_or(owner);
            let found: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| {
                    files.contains(&self.defs[c].file)
                        && self.def(c).owners.last().is_some_and(|o| o == item)
                })
                .collect();
            return Through::Module(one(&found));
        }
        let of_type: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&c| self.def(c).owners.last().is_some_and(|o| o == owner))
            .collect();
        if !of_type.is_empty() {
            return Through::Module(self.tiers(fi, &of_type, imported));
        }
        // `Tool.parse()`: a static method the type inherits, from a class
        // or, in Swift, a protocol's extension.
        if owner.starts_with(char::is_uppercase)
            && let Through::Module(found) = self.inherited(fi, owner, all, imported)
        {
            return Through::Module(found);
        }
        // A path never names a value: `std::fs::write()` in Rust,
        // `std::move()` in C++, is outside the tree, not a method of
        // something in it.
        if call.qualifier.is_some() {
            return Through::Module(None);
        }
        // `Peer.fromJson()`, `Provider.of()`: a capitalized name is a type,
        // in the tree or outside it, whose member the tree doesn't define;
        // not a value whose method any type could have.
        if owner.starts_with(char::is_uppercase) {
            return Through::Module(None);
        }
        Through::Other
    }

    /// The method `all` holds for a value of type `ty`, named in file `fi`
    /// from definition `from`: one of the type or its ancestors, found by
    /// name as `this` is (a C# partial class has a definition per file),
    /// else a C# extension method of the type, which may come from outside
    /// the tree.
    fn typed(
        &self,
        fi: usize,
        from: Option<usize>,
        ty: &str,
        all: &[usize],
        imported: &BTreeSet<usize>,
    ) -> Option<usize> {
        let (scope, name) = match ty.rsplit_once("::") {
            Some((scope, name)) => (Some(scope.to_owned()), name),
            None => (self.nested_in(fi, from, ty), ty),
        };
        let scope = scope.as_deref();
        if !self.outside[fi].contains(name)
            && self.type_in_tree(fi, from, scope, name)
            && let Through::Module(found) = self.inherited_in(fi, scope, name, all, imported)
        {
            return found;
        }
        let extended = self.lineage(name).into_iter().find_map(|types| {
            let extensions: Vec<usize> = all
                .iter()
                .copied()
                .filter(|&c| {
                    self.defs[c]
                        .sigs
                        .iter()
                        .any(|(_, e)| e.as_ref().is_some_and(|e| types.contains(e)))
                })
                .collect();
            (!extensions.is_empty()).then(|| self.tiers(fi, &extensions, imported))
        });
        if let Some(found) = extended {
            return found;
        }
        if self.sources[fi].lang != Some(Lang::Swift) || self.type_in_tree(fi, from, scope, name) {
            return None;
        }
        let found = self.outside_methods(Some(name), all);
        self.tiers(fi, &found, imported)
    }

    /// Whether no type of the tree is named `ty`.
    fn outside_type(&self, ty: &str) -> bool {
        !self
            .by_name
            .get(ty)
            .is_some_and(|found| found.iter().any(|&d| self.def(d).kind.is_type()))
    }

    /// The methods of `all` a Swift extension adds to a type outside the
    /// tree: those of `ty` when it has some, else those of any outside
    /// type, as `StringProtocol`'s for a `String`: which outside type
    /// conforms to which is not known here.
    fn outside_methods(&self, ty: Option<&str>, all: &[usize]) -> Vec<usize> {
        let of = |wanted: Option<&str>| -> Vec<usize> {
            all.iter()
                .copied()
                .filter(|&c| {
                    let def = self.def(c);
                    def.kind == DefKind::Method
                        && matches!(def.owners.as_slice(), [o]
                            if wanted.map_or_else(|| self.outside_type(o), |w| o == w))
                })
                .collect()
        };
        match ty.map(|t| of(Some(t))) {
            Some(own) if !own.is_empty() => own,
            _ => of(None),
        }
    }

    /// The top-level definitions named `name` in Rust or Python modules
    /// `files`, or where they re-export it from: `pub use roles::*` or
    /// `pub use roles::f` in a crate's `lib.rs`, `from .utils import echo`
    /// in a package's `__init__.py`. Compiling code imports only what a
    /// module defines or re-exports, so any `use` found on the way is a
    /// `pub use`.
    fn reexported(&self, files: &[usize], name: &str, depth: u8) -> Vec<usize> {
        let found: Vec<usize> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&c| files.contains(&self.defs[c].file) && self.def(c).owners.is_empty())
            .collect();
        if !found.is_empty() || depth == 0 {
            return found;
        }
        let mut out = BTreeSet::new();
        for b in files.iter().flat_map(|&f| &self.bindings[f]) {
            let next = match (&b.alias, &b.item) {
                (None, None) => name,
                (Some(alias), item) if alias == name => item.as_deref().unwrap_or(name),
                _ => continue,
            };
            let to = self.target_files(&b.target);
            if !to.is_empty() && to != files {
                out.extend(self.reexported(&to, next, depth - 1));
            }
        }
        out.into_iter().collect()
    }

    /// The declared type of a value that is a field, with the file that
    /// names that type: the field of the struct its base is.
    fn value_type(
        &self,
        fi: usize,
        value: &Receiver,
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, String)> {
        match value {
            Receiver::Typed(ty) => Some((fi, ty.clone())),
            Receiver::Result(inner) => self
                .returned(fi, inner, bindings, imported)
                .map(|(file, _, ty)| (file, ty)),
            Receiver::Field(base, name) => {
                let (file, ty) = self.value_type(fi, base, bindings, imported)?;
                // What a Go slice or map of a written type holds.
                if name == "[]"
                    && let Some(held) = ty.strip_prefix("[]")
                {
                    return Some((file, held.to_owned()));
                }
                let name_of = ty.rsplit("::").next().unwrap_or(&ty);
                let structs: Vec<usize> = self
                    .by_name
                    .get(name_of)?
                    .iter()
                    .copied()
                    .filter(|&c| self.def(c).kind.is_type() && self.reaches(file, c))
                    .collect();
                let at = self.tiers(file, &structs, &self.imported_files(&self.bindings[file]))?;
                let sf = self.defs[at].file;
                self.sources[sf]
                    .facts
                    .fields
                    .iter()
                    .find(|f| f.owner == name_of && f.name == *name)
                    .map(|f| (sf, f.ty.clone()))
            }
            _ => None,
        }
    }

    /// The type `call` returns, with the file and definition that name it:
    /// the return type its method declares. Overloads that return different
    /// types are told apart by the type the call is made on, as a C#
    /// extension method's `this` names it; else no type.
    fn returned(
        &self,
        fi: usize,
        call: &Call,
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, Option<usize>, String)> {
        let (method, _) = self.call(fi, call, bindings, imported)?;
        let at = &self.defs[method];
        let mut returns: BTreeSet<&str> =
            at.sigs.iter().filter_map(|(r, _)| r.as_deref()).collect();
        if returns.len() > 1 {
            let on = match &call.receiver {
                Receiver::Typed(ty) => Some(ty.clone()),
                Receiver::Result(inner) => {
                    self.returned(fi, inner, bindings, imported).map(|r| r.2)
                }
                _ => None,
            }?;
            let on = on.rsplit("::").next().unwrap_or(&on).to_owned();
            let lineage: BTreeSet<String> = self.lineage(&on).into_iter().flatten().collect();
            returns = at
                .sigs
                .iter()
                .filter(|(_, e)| e.as_ref().is_some_and(|e| lineage.contains(e)))
                .filter_map(|(r, _)| r.as_deref())
                .collect();
        }
        let [ty] = returns.into_iter().collect::<Vec<_>>()[..] else {
            return None;
        };
        Some((at.file, Some(at.def), ty.to_owned()))
    }

    /// The definition a call's receiver decides, `Some(None)` when it
    /// decides there is none; `None` when it leaves the call to its name.
    #[expect(
        clippy::option_option,
        reason = "three answers: this definition, none at all, or ask the name"
    )]
    fn by_receiver(
        &self,
        fi: usize,
        call: &Call,
        all: &[usize],
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<Option<(usize, Via)>> {
        let typed = |found: Option<usize>| Some(found.map(|c| (c, Via::Type)));
        match &call.receiver {
            Receiver::Unchecked => None,
            Receiver::Unknown | Receiver::Pending(..) => Some(None),
            Receiver::Typed(ty) => typed(self.typed(fi, call.from, ty, all, imported)),
            // The type is written where the method is: its file names it.
            Receiver::Result(inner) => match self.returned(fi, inner, bindings, imported) {
                Some((file, from, ty)) => typed(self.typed(file, from, &ty, all, imported)),
                None => Some(None),
            },
            Receiver::Field(..) => match self.value_type(fi, &call.receiver, bindings, imported) {
                Some((file, ty)) => typed(self.typed(file, None, &ty, all, imported)),
                None => Some(None),
            },
            Receiver::Block(around) => self
                .in_block(fi, around, all, bindings, imported, 4)
                .map(|found| Some((found, Via::Type))),
            // Where the context says nothing, the name decides, as before.
            Receiver::Expected(context) => {
                let expect = self.expected(fi, context, bindings, imported)?;
                let found = if call.name == "init" {
                    self.type_def(expect.file, &expect.ty, imported)
                } else {
                    self.typed(expect.file, None, &expect.ty, all, imported)
                };
                found.map(|c| Some((c, Via::Type)))
            }
        }
    }

    /// The type Swift's `.f(…)` is a member of: the one its context
    /// expects, written with the names of `file`.
    fn expected(
        &self,
        fi: usize,
        context: &Context,
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<Expect> {
        match context {
            Context::Type(ty, item) => Some(Expect {
                file: fi,
                ty: ty.clone(),
                item: item.clone(),
            }),
            Context::Argument(Receiver::Result(outer), label) => {
                let (taker, _) = self.call(fi, outer, bindings, imported)?;
                self.parameter(taker, outer.labels.as_deref(), label)
            }
            Context::Argument(..) => None,
            Context::Element(inner) => {
                let around = self.expected(fi, inner, bindings, imported)?;
                if let Some(item) = around.item {
                    return Some(Expect {
                        file: around.file,
                        ty: item,
                        item: None,
                    });
                }
                // `[.short, .long]` for a type an array literal builds:
                // the type its `init(arrayLiteral:)` takes many of.
                let (file, owner, param) =
                    self.inits_of(&around.ty)
                        .into_iter()
                        .find_map(|(file, init)| {
                            let p = init.params.iter().find(|p| p.label == "arrayLiteral")?;
                            Some((file, &init.owner, p))
                        })?;
                let scope = owner.rsplit("::").next();
                Some(Expect {
                    file,
                    ty: self.nested_type(file, scope, param.item.as_ref()?),
                    item: None,
                })
            }
        }
    }

    /// The parameter of `label` (`_` for none) of what `taker` is: a
    /// function's own, or a type's initializers. Of the overloads the
    /// labels fit, all must declare one type.
    fn parameter(&self, taker: usize, labels: Option<&[String]>, label: &str) -> Option<Expect> {
        let at = &self.defs[taker];
        let def = self.def(taker);
        // Each list with the file it is in and the type it sits in, whose
        // nested types its parameters may name bare: `Kind` in
        // `ArgumentDefinition` is `ArgumentDefinition.Kind`.
        let lists: Vec<(usize, Option<&str>, &Vec<Param>)> = if def.kind.is_type() {
            let mut path = def.owners.clone();
            path.push(def.name.clone());
            let path = path.join("::");
            self.inits_of(&def.name)
                .into_iter()
                .filter(|(_, init)| init.owner == path || init.owner == def.name)
                .map(|(file, init)| (file, Some(def.name.as_str()), &init.params))
                .collect()
        } else {
            let scope = def.owners.last().map(String::as_str);
            at.params
                .iter()
                .flatten()
                .map(|p| (at.file, scope, p))
                .collect()
        };
        let found: BTreeSet<(usize, String, Option<String>)> = lists
            .into_iter()
            .filter(|(_, _, params)| labels.is_none_or(|l| fits(params, l)))
            .filter_map(|(file, scope, params)| {
                let mut named = params.iter().filter(|p| p.label == label);
                let (Some(p), None) = (named.next(), named.next()) else {
                    return None;
                };
                let nested = |ty: &String| self.nested_type(file, scope, ty);
                Some((file, nested(p.ty.as_ref()?), p.item.as_ref().map(nested)))
            })
            .collect();
        let mut found = found.into_iter();
        match (found.next(), found.next()) {
            (Some((file, ty, item)), None) => Some(Expect { file, ty, item }),
            _ => None,
        }
    }

    /// `ty` as `Scope::ty` when it names a type nested in `scope`.
    fn nested_type(&self, fi: usize, scope: Option<&str>, ty: &str) -> String {
        match scope {
            Some(scope) if !ty.contains("::") && self.type_in_tree(fi, None, Some(scope), ty) => {
                format!("{scope}::{ty}")
            }
            _ => ty.to_owned(),
        }
    }

    /// The Swift initializers of the types named `ty`, by its last name,
    /// with their files.
    fn inits_of(&self, ty: &str) -> Vec<(usize, &crate::extract::Init)> {
        let name = ty.rsplit("::").next().unwrap_or(ty);
        self.sources
            .iter()
            .enumerate()
            .filter(|(_, s)| s.lang == Some(Lang::Swift))
            .flat_map(|(fi, s)| s.facts.inits.iter().map(move |i| (fi, i)))
            .filter(|(_, i)| i.owner.rsplit("::").next() == Some(name))
            .collect()
    }

    /// The type `ty` names where `fi` writes it: `Foo`, or `Outer::Inner`.
    fn type_def(&self, fi: usize, ty: &str, imported: &BTreeSet<usize>) -> Option<usize> {
        let (scope, name) = match ty.rsplit_once("::") {
            Some((scope, name)) => (Some(scope.rsplit("::").next().unwrap_or(scope)), name),
            None => (None, ty),
        };
        let types: Vec<usize> = self
            .by_name
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&c| {
                let def = self.def(c);
                def.kind.is_type()
                    && self.reaches(fi, c)
                    && scope.is_none_or(|s| def.owners.last().is_some_and(|o| o == s))
            })
            .collect();
        self.tiers(fi, &types, imported)
    }

    /// The method of the receiver of the closures around a call that fits:
    /// `around` is the call the innermost closure is passed to; closures
    /// further out are tried next, as Kotlin looks a bare name up.
    fn in_block(
        &self,
        fi: usize,
        around: &Receiver,
        all: &[usize],
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
        depth: u8,
    ) -> Option<usize> {
        let Receiver::Result(outer) = around else {
            return None;
        };
        // A function from outside the tree, `with(…) { }` or `repeat(3) { }`,
        // is passed over: its closure's receiver is not known here.
        if let Some((taker, _)) = self.call(fi, outer, bindings, imported) {
            let at = &self.defs[taker];
            if let Some(ty) = &at.block
                && let Some(found) = self.typed(at.file, Some(at.def), ty, all, imported)
            {
                return Some(found);
            }
        }
        match &outer.receiver {
            Receiver::Block(further) if depth > 0 => {
                self.in_block(fi, further, all, bindings, imported, depth - 1)
            }
            _ => None,
        }
    }

    /// Whether the tree defines the type a receiver is declared with:
    /// `scope` must be the name it sits in. A Ruby constant written bare is
    /// looked up in the modules around the call, then at the top: inside
    /// `Rack::Protection`, `Request` is not `Sinatra::Request`.
    fn type_in_tree(
        &self,
        fi: usize,
        from: Option<usize>,
        scope: Option<&str>,
        name: &str,
    ) -> bool {
        let defs = &self.sources[fi].facts.defs;
        let nesting: Vec<&str> = from.map_or_else(Vec::new, |d| {
            let def = &defs[d];
            let mut names: Vec<&str> = def.owners.iter().map(String::as_str).collect();
            if def.kind.is_type() {
                names.push(&def.name);
            }
            names
        });
        let ruby = self.sources[fi].lang == Some(Lang::Ruby);
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .filter(|&&c| self.def(c).kind.is_type() && self.reaches(fi, c))
            .any(|&c| {
                let owners = &self.def(c).owners;
                match scope {
                    Some(scope) => owners.last().is_some_and(|o| o == scope),
                    None if ruby => {
                        owners.len() <= nesting.len()
                            && owners.iter().zip(&nesting).all(|(a, b)| a == b)
                    }
                    None => true,
                }
            })
    }

    /// A method of `own` or of what it inherits, the nearest level first;
    /// `Through::Other` when no level has one by that name.
    fn inherited(
        &self,
        fi: usize,
        own: &str,
        all: &[usize],
        imported: &BTreeSet<usize>,
    ) -> Through {
        self.inherited_in(fi, None, own, all, imported)
    }

    /// `inherited`, with `own` a type nested in `scope`: of the six
    /// `Builder`s of a file, the methods of `Row`'s.
    fn inherited_in(
        &self,
        fi: usize,
        scope: Option<&str>,
        own: &str,
        all: &[usize],
        imported: &BTreeSet<usize>,
    ) -> Through {
        let found = self
            .lineage(own)
            .into_iter()
            .enumerate()
            .find_map(|(level, types)| {
                let of_type: Vec<usize> = all
                    .iter()
                    .copied()
                    .filter(|&c| {
                        let def = self.def(c);
                        let owners = &def.owners;
                        def.kind == DefKind::Method
                            && owners.last().is_some_and(|o| types.contains(o))
                            && (level > 0
                                || scope.is_none_or(|s| {
                                    owners.len() >= 2 && owners[owners.len() - 2] == s
                                }))
                    })
                    .collect();
                (!of_type.is_empty()).then(|| self.tiers(fi, &of_type, imported))
            });
        found.map_or(Through::Other, Through::Module)
    }

    /// The type a bare type name `name` sits in, seen from definition `from`
    /// of file `fi`, when it names a type nested in one around `from`:
    /// `Builder` in a method of `Row.Builder` is `Row`'s.
    fn nested_in(&self, fi: usize, from: Option<usize>, name: &str) -> Option<String> {
        if !self.sources[fi].lang.is_some_and(Lang::implicit_this) {
            return None;
        }
        let defs = &self.sources[fi].facts.defs;
        let def = &defs[from?];
        let mut around = def.owners.clone();
        if def.kind.is_type() {
            around.push(def.name.clone());
        }
        (1..=around.len()).rev().find_map(|depth| {
            let scope = &around[..depth];
            defs.iter()
                .any(|d| d.kind.is_type() && d.name == name && d.owners == scope)
                .then(|| scope[depth - 1].clone())
        })
    }

    /// `ty`, then the types it inherits from, then theirs: a level per
    /// step, by name, a few levels deep.
    fn lineage(&self, ty: &str) -> Vec<BTreeSet<String>> {
        let mut seen = BTreeSet::from([ty.to_owned()]);
        let mut levels = vec![seen.clone()];
        for _ in 0..4 {
            let last = levels.last().cloned().unwrap_or_default();
            let next: BTreeSet<String> = last
                .iter()
                .flat_map(|t| self.parents.get(t.as_str()).into_iter().flatten())
                .map(|t| (*t).to_owned())
                .filter(|t| !seen.contains(t))
                .collect();
            if next.is_empty() {
                break;
            }
            seen.extend(next.iter().cloned());
            levels.push(next);
        }
        levels
    }

    fn type_named(
        &self,
        fi: usize,
        name: &str,
        bindings: &[Binding],
        imported: &BTreeSet<usize>,
    ) -> Option<(usize, Via)> {
        let types: Vec<usize> = self
            .by_name
            .get(name)?
            .iter()
            .copied()
            .filter(|&c| self.def(c).kind.is_type() && self.reaches(fi, c))
            .collect();
        if let Some(b) = bindings.iter().find(|b| b.alias.as_deref() == Some(name)) {
            let files = self.target_files(&b.target);
            if files.is_empty() {
                return None;
            }
            let item = b.item.as_deref().unwrap_or(name);
            let found: Vec<usize> = self
                .by_name
                .get(item)?
                .iter()
                .copied()
                .filter(|&c| files.contains(&self.defs[c].file) && self.def(c).kind.is_type())
                .collect();
            return one(&found).map(|c| (c, Via::Import));
        }
        self.tiers(fi, &types, imported)
            .map(|c| (c, self.place(fi, c, imported)))
    }

    /// The tier of `tiers` that definition `c` sits in, seen from file `fi`.
    /// The first tier with a candidate decides, so the one the found
    /// definition sits in is the one that decided.
    fn place(&self, fi: usize, c: usize, imported: &BTreeSet<usize>) -> Via {
        let file = self.defs[c].file;
        if file == fi {
            Via::File
        } else if imported.contains(&file) {
            Via::ImportedFile
        } else if dir_of(&self.sources[file].path) == dir_of(&self.sources[fi].path) {
            Via::Folder
        } else {
            Via::Tree
        }
    }

    /// Same file, imported files, same directory, the whole tree: the first
    /// tier with a candidate decides.
    fn tiers(&self, fi: usize, candidates: &[usize], imported: &BTreeSet<usize>) -> Option<usize> {
        let dir = dir_of(&self.sources[fi].path);
        let in_file = |c: &usize| self.defs[*c].file == fi;
        let in_imports = |c: &usize| imported.contains(&self.defs[*c].file);
        let in_dir = |c: &usize| dir_of(&self.sources[self.defs[*c].file].path) == dir;
        let tiers: [&dyn Fn(&usize) -> bool; 4] = [&in_file, &in_imports, &in_dir, &|_| true];
        // A shell function exists only once its file is sourced.
        let lang = self.sources[fi].lang;
        let reach = if lang.is_some_and(Lang::lexical) {
            1
        } else if lang.is_some_and(Lang::sourced) {
            2
        } else {
            tiers.len()
        };
        for tier in &tiers[..reach] {
            let found: Vec<usize> = candidates.iter().copied().filter(|c| tier(c)).collect();
            if !found.is_empty() {
                return one(&found);
            }
        }
        None
    }

    fn import(&self, s: &Source, i: &Import) -> Vec<Binding> {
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

    // Lua

    /// `require("app.util")`: the one file in the tree whose path ends in
    /// `app/util.lua` or `app/util/init.lua`. A standard library is
    /// nowhere; another module is outside the tree.
    fn lua_require(&self, i: &Import) -> Binding {
        let spec = i.path.replace('.', "/");
        let tails = [format!("/{spec}.lua"), format!("/{spec}/init.lua")];
        let found: Vec<&&str> = self
            .by_path
            .keys()
            .filter(|p| {
                tails
                    .iter()
                    .any(|t| p.ends_with(t.as_str()) || **p == &t[1..])
            })
            .collect();
        let first = i.path.split(['.', '/']).next().unwrap_or(&i.path);
        let standard = matches!(
            first,
            "string" | "table" | "math" | "io" | "os" | "coroutine" | "debug" | "utf8" | "package"
        );
        let target = match found.as_slice() {
            [one] => Target::File((**one).to_owned()),
            [] if !standard => Target::External(format!("module:lua:{first}")),
            _ => Target::Nowhere,
        };
        Binding {
            alias: i.alias.clone(),
            target,
            ..Binding::default()
        }
    }

    // Elixir

    /// `alias App.Util.Strings`, `import App.Format`: the file that defines
    /// the module. A module of the standard library is nowhere; another is
    /// outside the tree.
    fn elixir_import(&self, i: &Import) -> Binding {
        let path = i.path.as_str();
        let last = path.rsplit('.').next().unwrap_or(path);
        let files: BTreeSet<usize> = [path, last]
            .iter()
            .filter_map(|n| self.by_name.get(*n))
            .flatten()
            .filter(|&&c| {
                let d = self.def(c);
                matches!(d.kind, DefKind::Module | DefKind::Interface)
                    && self.sources[self.defs[c].file].lang == Some(Lang::Elixir)
                    && module_name(d) == path
            })
            .map(|&c| self.defs[c].file)
            .collect();
        let first = path.split('.').next().unwrap_or(path);
        let target = match files.iter().collect::<Vec<_>>().as_slice() {
            [one] => Target::File(self.sources[**one].path.clone()),
            [] if !ELIXIR_STANDARD.contains(&first) => {
                Target::External(format!("module:elixir:{first}"))
            }
            _ => Target::Nowhere,
        };
        Binding {
            alias: i.alias.clone(),
            item: i.item.clone(),
            target,
            ..Binding::default()
        }
    }

    // Terraform

    /// A Terraform reference: a name of the module, the folder the file is
    /// in; `module.network.subnet_id`, the output of the module's own
    /// folder that a `module` block's `source` names.
    fn hcl_read(&self, fi: usize, read: &Call) -> Option<(usize, Via)> {
        let in_dir = |name: &str, dir: &str| -> Vec<usize> {
            self.by_name
                .get(name)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&c| {
                    let file = &self.sources[self.defs[c].file];
                    file.lang == Some(Lang::Hcl) && dir_of(&file.path) == dir
                })
                .collect()
        };
        let parts: Vec<&str> = read.name.split('.').collect();
        if let ["module", call, output] = parts.as_slice() {
            // The `module` block may sit in another file of the folder.
            let alias = format!("module.{call}");
            let b = self
                .by_dir
                .get(dir_of(&self.sources[fi].path))
                .into_iter()
                .flatten()
                .filter_map(|&f| self.bindings.get(f))
                .flatten()
                .find(|b| b.alias.as_deref() == Some(alias.as_str()))?;
            let Target::Package(child) = &b.target else {
                return None;
            };
            let found = in_dir(&format!("output.{output}"), child.trim_end_matches('/'));
            return one(&found).map(|c| (c, Via::Import));
        }
        let found = in_dir(&read.name, dir_of(&self.sources[fi].path));
        one(&found).map(|c| {
            let via = if self.defs[c].file == fi {
                Via::File
            } else {
                Via::Folder
            };
            (c, via)
        })
    }

    /// `module "network" { source = "./modules/network" }`: the folder,
    /// which is a module of its own.
    fn hcl_module(&self, path: &str, i: &Import) -> Binding {
        let target = normalize(&join(dir_of(path), &i.path))
            .filter(|dir| self.by_dir.contains_key(dir.as_str()))
            .map_or(Target::Nowhere, |dir| Target::Package(format!("{dir}/")));
        Binding {
            alias: i.alias.clone(),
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

    // Rust

    /// A call through a module path, `shop_tax::rate()`,
    /// `crate::store::open()` or `super::helper()`, read like a `use`.
    fn rust_path_call(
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
    fn module_parents(&self) -> HashMap<usize, usize> {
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

    fn rust_crate_src(&self, path: &str) -> Option<String> {
        self.rust_crates
            .values()
            .filter(|dir| dir.is_empty() || path.starts_with(&format!("{dir}/")))
            .max_by_key(|dir| dir.len())
            .map(|dir| join(dir, "src"))
    }

    fn rust_import(&self, path: &str, i: &Import) -> Vec<Binding> {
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
            name => match self.rust_crates.get(name) {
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

/// What the path before a Rust call names.
enum Through {
    /// A module, in the tree or outside it: it alone decides the link.
    Module(Option<usize>),
    /// Something the other rules read: a name this file imports, or a type
    /// (`Store::new()`).
    Other,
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

/// Whether parameters `params` take arguments labeled `labels` in order:
/// each parameter takes the next argument if its label matches, and one a
/// call may leave out takes none; one taking many values takes the
/// unlabeled arguments after its own.
fn fits(params: &[Param], labels: &[String]) -> bool {
    let mut at = 0;
    for p in params {
        if labels.get(at) == Some(&p.label) {
            at += 1;
            while p.many && labels.get(at).is_some_and(|l| l == "_") {
                at += 1;
            }
        } else if !p.optional && !p.many {
            return false;
        }
    }
    at == labels.len()
}

/// The full name of an Elixir module: `App.Runner.Inner` of `defmodule
/// Inner` inside `App.Runner`.
fn module_name(d: &crate::extract::Def) -> String {
    let mut parts = d.owners.clone();
    parts.push(d.name.clone());
    parts.join(".")
}

/// The modules of Elixir and Erlang/OTP an Elixir file names without a
/// dependency.
const ELIXIR_STANDARD: [&str; 52] = [
    "Kernel",
    "Enum",
    "String",
    "Map",
    "List",
    "Keyword",
    "Logger",
    "GenServer",
    "Supervisor",
    "Agent",
    "Task",
    "Process",
    "Application",
    "IO",
    "File",
    "Path",
    "System",
    "Regex",
    "Integer",
    "Float",
    "Tuple",
    "Access",
    "Stream",
    "Range",
    "MapSet",
    "DateTime",
    "Date",
    "Time",
    "NaiveDateTime",
    "Calendar",
    "Code",
    "Macro",
    "Module",
    "Protocol",
    "Registry",
    "DynamicSupervisor",
    "Node",
    "Port",
    "URI",
    "Base",
    "Bitwise",
    "Inspect",
    "ExUnit",
    "Mix",
    "EEx",
    "IEx",
    "Record",
    "Exception",
    "Function",
    "Atom",
    "OptionParser",
    "Config",
];

fn one(found: &[usize]) -> Option<usize> {
    match found {
        [one] => Some(*one),
        _ => None,
    }
}

/// The packages a Cargo.toml depends on, by name with `_` for `-`: each key
/// of a dependency table, or its `package = "…"` when it renames one.
fn cargo_dependencies(text: &str) -> Vec<String> {
    let mut out = vec![];
    let mut table = String::new();
    for line in text.lines().map(|l| uncommented(l.trim(), "#")) {
        if let Some(header) = line.strip_prefix('[') {
            header.trim_end_matches(']').trim().clone_into(&mut table);
            // `[dependencies.foo]` names its package in the header.
            if let Some((t, name)) = table.rsplit_once("dependencies.")
                && (t.is_empty() || t.ends_with('-') || t.ends_with('.'))
            {
                out.push(unquoted(name).replace('-', "_"));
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
        out.push(unquoted(renamed.unwrap_or(key)).replace('-', "_"));
    }
    out
}

/// A Rust package's directory and the package directories its code can
/// call.
type Reach = (Rc<str>, Rc<BTreeSet<String>>);

/// For each file in a Rust package, its package and what it can call: the
/// package itself and what it depends on, also through the packages it
/// depends on (a re-export reaches further than the manifest says).
fn rust_reach(
    sources: &[Source],
    crates: &BTreeMap<String, String>,
    deps: &BTreeMap<String, Vec<String>>,
) -> Vec<Option<Reach>> {
    let mut by_dir: BTreeMap<&str, Reach> = BTreeMap::new();
    for dir in deps.keys() {
        let mut seen = BTreeSet::from([dir.clone()]);
        let mut todo = vec![dir.clone()];
        while let Some(d) = todo.pop() {
            for name in deps.get(&d).into_iter().flatten() {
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
fn cargo_package_name(text: &str) -> Option<String> {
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
fn uncommented<'a>(line: &'a str, marker: &str) -> &'a str {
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
fn unquoted(value: &str) -> &str {
    let value = value.trim();
    ['"', '\'']
        .into_iter()
        .find_map(|q| value.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(value)
}

/// The paths a Rust `use` tree names, each with its `as` alias:
/// `a::{b, c::{d as e}}` → `a::b`, `a::c::d as e`. `self` inside braces
/// names the module before them.
pub(crate) fn expand_use(text: &str) -> Vec<(Vec<String>, Option<String>)> {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = vec![];
    expand(&text, &[], &mut out);
    out
}

fn expand(text: &str, prefix: &[String], out: &mut Vec<(Vec<String>, Option<String>)>) {
    let text = text.trim().trim_start_matches("::");
    // Broken code can put `}` first: then the text stays as it is.
    if let (Some(open), Some(close)) = (text.find('{'), text.rfind('}'))
        && open < close
    {
        let mut base = prefix.to_vec();
        base.extend(segments(text[..open].trim_end_matches(':')));
        for part in split_top(&text[open + 1..close]) {
            expand(part, &base, out);
        }
        return;
    }
    let (path, alias) = match text.split_once(" as ") {
        Some((p, a)) => (p, Some(a.trim().to_owned())),
        None => (text, None),
    };
    let mut all = prefix.to_vec();
    all.extend(segments(path));
    if all.last().is_some_and(|s| s == "self") {
        all.pop();
    }
    if !all.is_empty() {
        out.push((all, alias));
    }
}

fn segments(path: &str) -> impl Iterator<Item = String> + '_ {
    path.split("::")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Splits on the commas that are not inside braces.
fn split_top(text: &str) -> Vec<&str> {
    let mut parts = vec![];
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

/// Documents: a node for each heading, nested as the headings are, an
/// edge for each link to a file or heading in the tree, and one for each
/// code span that names a file or exactly one definition. A link that
/// leads outside the tree or to nothing is no edge.
impl Resolver<'_> {
    fn documents(&self, nodes: &mut Vec<Node>, edges: &mut Vec<Edge>) {
        let names = Names::new(nodes);
        let mut mentions = vec![];
        for s in self.sources {
            let Some(doc) = &s.doc else {
                continue;
            };
            let id = |at: Option<usize>| {
                at.map_or_else(
                    || s.path.clone(),
                    |at| section_id(&s.path, &doc.sections[at].slug),
                )
            };
            for (at, section) in doc.sections.iter().enumerate() {
                nodes.push(Node {
                    id: id(Some(at)),
                    label: section.title.clone(),
                    kind: "section".to_owned(),
                    file: s.path.clone(),
                    line: section.line,
                    words: vec![],
                });
                edges.push(Edge {
                    source: id(section.parent),
                    target: id(Some(at)),
                    relation: "contains".to_owned(),
                    file: s.path.clone(),
                    line: section.line,
                    via: None,
                });
            }
            for link in &doc.links {
                let Some(target) = self.link_target(&s.path, &link.dest) else {
                    continue;
                };
                let source = id(link.from);
                if source != target {
                    edges.push(Edge {
                        source,
                        target,
                        relation: "links".to_owned(),
                        file: s.path.clone(),
                        line: link.line,
                        via: None,
                    });
                }
            }
            for mention in &doc.mentions {
                let target = self
                    .mentioned_file(&s.path, &mention.text)
                    .or_else(|| names.find(nodes, &mention.text));
                let Some(target) = target else {
                    continue;
                };
                let source = id(mention.from);
                if source != target && target != s.path {
                    mentions.push(Edge {
                        source,
                        target,
                        relation: "mentions".to_owned(),
                        file: s.path.clone(),
                        line: mention.line,
                        via: None,
                    });
                }
            }
        }
        edges.append(&mut mentions);
    }

    /// The file a code span names as a path (`src/doc.rs`, `docs/`,
    /// `main.rs:12`): from the document's folder, else from the root, else
    /// the one file whose path ends so. A folder stands for its `README.md`.
    fn mentioned_file(&self, from: &str, text: &str) -> Option<String> {
        let text = text.trim();
        let path = text
            .rsplit_once(':')
            .filter(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '-'))
            .map_or(text, |(p, _)| p);
        let looks_like_path = path.contains('/')
            || path
                .rsplit_once('.')
                .is_some_and(|(stem, ext)| !stem.is_empty() && is_extension(ext));
        if !looks_like_path
            || path.starts_with('~')
            || path.contains(['*', '?', '{', ' ', '<', '$'])
            || has_scheme(path)
            || path.starts_with("//")
        {
            return None;
        }
        let as_file = |p: String| -> Option<String> {
            if self.exists(&p) {
                return Some(p);
            }
            let readme = join(&p, "README.md");
            self.exists(&readme).then_some(readme)
        };
        let local = match path.strip_prefix('/') {
            Some(rooted) => normalize(rooted),
            None => normalize(&join(dir_of(from), path)),
        };
        if let Some(found) = local.filter(|p| !p.is_empty()).and_then(as_file) {
            return Some(found);
        }
        let tail = normalize(path).filter(|p| !p.is_empty())?;
        if let Some(found) = as_file(tail.clone()) {
            return Some(found);
        }
        self.ending(&format!("/{tail}"))
    }

    /// The node a link in the document at `from` points to: a heading when
    /// the anchor names one, else the file. A folder stands for its
    /// `README.md`, as on GitHub, and `/` starts at the root of the tree.
    fn link_target(&self, from: &str, dest: &str) -> Option<String> {
        if has_scheme(dest) || dest.starts_with("//") {
            return None;
        }
        let (path, anchor) = dest.split_once('#').unwrap_or((dest, ""));
        let path = decode(path.split_once('?').map_or(path, |(p, _)| p));
        let file = if path.is_empty() {
            from.to_owned()
        } else if let Some(rooted) = path.strip_prefix('/') {
            normalize(rooted)?
        } else {
            normalize(&join(dir_of(from), &path))?
        };
        let file = if self.exists(&file) {
            file
        } else {
            let readme = join(&file, "README.md");
            if !self.exists(&readme) {
                return None;
            }
            readme
        };
        let anchor = decode(anchor).to_lowercase();
        let named = !anchor.is_empty()
            && self.sources[self.by_path[file.as_str()]]
                .doc
                .as_ref()
                .is_some_and(|d| d.sections.iter().any(|s| s.slug == anchor));
        Some(if named {
            section_id(&file, &anchor)
        } else {
            file
        })
    }
}

/// `rs`, `md`, `toml`: what ends a file name, as opposed to the method in
/// `store.save` or the version in `v1.2`.
fn is_extension(ext: &str) -> bool {
    (1..=10).contains(&ext.len())
        && ext
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && ext.starts_with(|c: char| c.is_ascii_lowercase())
}

/// Definitions by their own name, the part after the last `::`, for the
/// code spans of documents.
struct Names {
    by_name: HashMap<String, Vec<usize>>,
}

impl Names {
    fn new(nodes: &[Node]) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, node) in nodes.iter().enumerate() {
            if matches!(
                node.kind.as_str(),
                "file" | "section" | "package" | "module"
            ) {
                continue;
            }
            let own = node.label.rsplit("::").next().unwrap_or_default();
            by_name.entry(own.to_owned()).or_default().push(at);
        }
        Names { by_name }
    }

    /// The definition a code span names, when it is shaped like code
    /// (`Store::save`, `tax.Rate`, `send_report`, `run()`, `OrderClient`) and
    /// exactly one definition fits: by its name or the end of its id first,
    /// else by a name qualified with its owner, file or folder. A plain word
    /// (`build`, `Windows`, `INFO`) is too often a command, a product or a
    /// value that one definition happens to share.
    fn find(&self, nodes: &[Node], text: &str) -> Option<String> {
        let name = text.trim();
        let (name, called) = match name.strip_suffix("()") {
            Some(n) => (n, true),
            None => (name, false),
        };
        let parts: Vec<&str> = name.split("::").flat_map(|p| p.split('.')).collect();
        let ident = |p: &str| {
            p.starts_with(|c: char| c.is_alphabetic() || c == '_')
                && p.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        if !parts.iter().all(|p| ident(p)) {
            return None;
        }
        let own = parts[parts.len() - 1];
        let humped =
            own.chars().any(char::is_lowercase) && own.chars().skip(1).any(char::is_uppercase);
        let code_shaped = called || parts.len() > 1 || own.contains('_') || humped;
        if !code_shaped {
            return None;
        }
        let candidates = self.by_name.get(own)?;
        let pick = |fits: &dyn Fn(&Node) -> bool| -> Vec<usize> {
            candidates
                .iter()
                .copied()
                .filter(|&at| fits(&nodes[at]))
                .collect()
        };
        let mut hits = pick(&|n| {
            crate::lookup::same(&n.label, name, false)
                || crate::lookup::ends_with(&n.id, name, false)
        });
        if hits.is_empty() {
            hits = pick(&|n| crate::lookup::qualified(n, name, false));
        }
        match hits.as_slice() {
            [one] => Some(nodes[*one].id.clone()),
            _ => None,
        }
    }
}

/// `docs/plan.md#open`: the file and the heading's anchor, as a link writes it.
pub(crate) fn section_id(path: &str, slug: &str) -> String {
    format!("{path}#{slug}")
}

/// `https:`, `mailto:` and the like: the link leaves the tree.
fn has_scheme(dest: &str) -> bool {
    dest.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// `%20` → ` `; text that doesn't decode to UTF-8 stays as written.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(b)) => {
                out.push(b);
                at += 3;
            }
            (b, _) => {
                out.push(b);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{cargo_dependencies, expand_use, normalize};

    fn paths(text: &str) -> Vec<String> {
        expand_use(text)
            .into_iter()
            .map(|(s, a)| match a {
                Some(a) => format!("{} as {a}", s.join("::")),
                None => s.join("::"),
            })
            .collect()
    }

    #[test]
    fn use_trees_expand_to_paths() {
        assert_eq!(paths("std::io"), ["std::io"]);
        assert_eq!(
            paths("crate::a::{self, b, c::{d as e, *}}"),
            [
                "crate::a",
                "crate::a::b",
                "crate::a::c::d as e",
                "crate::a::c::*"
            ]
        );
        assert_eq!(paths("super::x as y"), ["super::x as y"]);
    }

    #[test]
    fn a_closing_brace_before_the_opening_one_is_left_unexpanded() {
        assert_eq!(paths("a::}b{"), ["a::}b{"]);
    }

    #[test]
    fn dependencies_with_comments_and_single_quotes_are_read() {
        let text = "[dependencies] # local\nfoo-bar = { path = '../a' } # a\nbaz = { package = 'qux', path = '../b' }\n";
        assert_eq!(cargo_dependencies(text), ["foo_bar", "qux"]);
    }

    #[test]
    fn paths_normalize() {
        assert_eq!(normalize("a/./b/../c").as_deref(), Some("a/c"));
        assert_eq!(normalize("../x"), None);
    }
}
