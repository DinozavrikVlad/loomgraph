//! The index store a Swift build writes with `-index-store-path`, read
//! through the toolchain's `libIndexStore` and its C API. No SCIP indexer
//! exists for Swift; the store lists the same: every occurrence of a
//! symbol, its roles, and the symbol a call is made from.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use loomgraph::graph::Graph;
use scip::types::PositionEncoding;

use crate::{Lifted, Nodes, Score, graph_pairs, is_call};

/// `indexstore_symbol_role_t`.
pub mod role {
    pub const DEFINITION: u64 = 1 << 1;
    pub const CALL: u64 = 1 << 5;
    pub const IMPLICIT: u64 = 1 << 8;
    pub const CHILD_OF: u64 = 1 << 9;
    pub const EXTENDED_BY: u64 = 1 << 14;
    pub const CALLED_BY: u64 = 1 << 13;
    pub const ACCESSOR_OF: u64 = 1 << 15;
    pub const CONTAINED_BY: u64 = 1 << 16;
}

/// `indexstore_symbol_kind_t`, the kinds a call lands on or is made from.
pub mod kind {
    pub const ENUM: i32 = 5;
    pub const STRUCT: i32 = 6;
    pub const CLASS: i32 = 7;
    pub const PROTOCOL: i32 = 8;
    pub const EXTENSION: i32 = 9;
    pub const FUNCTION: i32 = 12;
    pub const VARIABLE: i32 = 13;
    pub const INSTANCE_METHOD: i32 = 16;
    pub const CLASS_METHOD: i32 = 17;
    pub const STATIC_METHOD: i32 = 18;
    pub const INSTANCE_PROPERTY: i32 = 19;
    pub const CLASS_PROPERTY: i32 = 20;
    pub const STATIC_PROPERTY: i32 = 21;
    pub const CONSTRUCTOR: i32 = 22;
    pub const DESTRUCTOR: i32 = 23;
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub usr: String,
    pub name: String,
    pub kind: i32,
}

#[derive(Debug, Clone)]
pub struct Occurrence {
    pub symbol: Symbol,
    pub roles: u64,
    /// From 1; the column counts UTF-8 bytes.
    pub line: u32,
    pub column: u32,
    /// Each relation's roles and the symbol it names.
    pub relations: Vec<(u64, Symbol)>,
}

#[derive(Debug)]
pub struct File {
    /// As the compiler was given it: absolute.
    pub path: PathBuf,
    pub occurrences: Vec<Occurrence>,
}

/// The records of the source files under `root` in the store at `store`.
///
/// # Errors
///
/// When the toolchain's `libIndexStore` can't be found or loaded, or the
/// store can't be read.
pub fn read(store: &Path, root: &Path) -> Result<Vec<File>, String> {
    imp::read(store, root)
}

/// `libIndexStore` beside the Swift toolchain on the `PATH`, or the one
/// `LIBINDEXSTORE` names.
#[cfg(unix)]
fn library() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("LIBINDEXSTORE") {
        return Ok(PathBuf::from(path));
    }
    let out = std::process::Command::new("swift")
        .arg("-print-target-info")
        .output()
        .map_err(|e| format!("swift -print-target-info: {e}"))?;
    let info: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("swift -print-target-info: {e}"))?;
    // `…/usr/lib/swift`: the library sits in `…/usr/lib`.
    let lib = info["paths"]["runtimeResourcePath"]
        .as_str()
        .map(Path::new)
        .and_then(Path::parent)
        .ok_or("swift -print-target-info gives no runtimeResourcePath")?;
    let name = if cfg!(target_os = "macos") {
        "libIndexStore.dylib"
    } else {
        "libIndexStore.so"
    };
    Ok(lib.join(name))
}

#[cfg(not(unix))]
mod imp {
    use super::{File, Path};

    pub fn read(_: &Path, _: &Path) -> Result<Vec<File>, String> {
        Err("reading an index store is done on macOS or Linux".to_owned())
    }
}

#[cfg(unix)]
mod imp {
    use std::collections::HashSet;
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::path::{Path, PathBuf};

    use super::{File, Occurrence, Symbol, library};

    const RTLD_NOW: c_int = 2;

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct StrRef {
        data: *const c_char,
        length: usize,
    }

    impl StrRef {
        fn text(self) -> String {
            if self.data.is_null() {
                return String::new();
            }
            // SAFETY: the library gives a pointer and a length into memory
            // it keeps alive while the reader that gave it is.
            let bytes = unsafe { std::slice::from_raw_parts(self.data.cast::<u8>(), self.length) };
            String::from_utf8_lossy(bytes).into_owned()
        }
    }

    type Ptr = *mut c_void;
    type Applier<T> = extern "C" fn(Ptr, T) -> bool;

    /// The functions of the C API used here, by their names in
    /// `indexstore.h`.
    struct Api {
        error_get_description: unsafe extern "C" fn(Ptr) -> *const c_char,
        store_create: unsafe extern "C" fn(*const c_char, *mut Ptr) -> Ptr,
        store_units_apply_f: unsafe extern "C" fn(Ptr, u32, Ptr, Applier<StrRef>) -> bool,
        unit_reader_create: unsafe extern "C" fn(Ptr, *const c_char, *mut Ptr) -> Ptr,
        unit_reader_dispose: unsafe extern "C" fn(Ptr),
        unit_reader_dependencies_apply_f: unsafe extern "C" fn(Ptr, Ptr, Applier<Ptr>) -> bool,
        unit_dependency_get_kind: unsafe extern "C" fn(Ptr) -> c_int,
        unit_dependency_get_filepath: unsafe extern "C" fn(Ptr) -> StrRef,
        unit_dependency_get_name: unsafe extern "C" fn(Ptr) -> StrRef,
        record_reader_create: unsafe extern "C" fn(Ptr, *const c_char, *mut Ptr) -> Ptr,
        record_reader_dispose: unsafe extern "C" fn(Ptr),
        record_reader_occurrences_apply_f: unsafe extern "C" fn(Ptr, Ptr, Applier<Ptr>) -> bool,
        occurrence_get_symbol: unsafe extern "C" fn(Ptr) -> Ptr,
        occurrence_get_roles: unsafe extern "C" fn(Ptr) -> u64,
        occurrence_get_line_col: unsafe extern "C" fn(Ptr, *mut u32, *mut u32),
        occurrence_relations_apply_f: unsafe extern "C" fn(Ptr, Ptr, Applier<Ptr>) -> bool,
        symbol_relation_get_roles: unsafe extern "C" fn(Ptr) -> u64,
        symbol_relation_get_symbol: unsafe extern "C" fn(Ptr) -> Ptr,
        symbol_get_kind: unsafe extern "C" fn(Ptr) -> c_int,
        symbol_get_name: unsafe extern "C" fn(Ptr) -> StrRef,
        symbol_get_usr: unsafe extern "C" fn(Ptr) -> StrRef,
    }

    /// A function pointer `dlsym` gave, as the type it has.
    ///
    /// # Safety
    ///
    /// `T` is the function pointer type of the symbol `found` names.
    unsafe fn cast<T>(found: Ptr) -> T {
        assert_eq!(size_of::<T>(), size_of::<Ptr>());
        // SAFETY: the caller's promise, and the sizes agree.
        unsafe { std::mem::transmute_copy::<Ptr, T>(&found) }
    }

    /// `dlerror()`'s text, or `what` when it gives none.
    fn last_error(what: &str) -> String {
        // SAFETY: dlerror returns null or a C string it owns.
        let text = unsafe { dlerror() };
        if text.is_null() {
            what.to_owned()
        } else {
            // SAFETY: not null, and NUL-terminated by dlerror.
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        }
    }

    impl Api {
        fn load(path: &Path) -> Result<Api, String> {
            let name = CString::new(path.as_os_str().as_encoded_bytes())
                .map_err(|_| format!("{}: a NUL in the path", path.display()))?;
            // SAFETY: a C string; the handle is never closed, so what it
            // gives stays valid for the life of the program.
            let handle = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
            if handle.is_null() {
                return Err(last_error(&path.display().to_string()));
            }
            macro_rules! symbol {
                ($name:literal) => {{
                    let c = CString::new(concat!("indexstore_", $name)).expect("no NUL");
                    // SAFETY: a valid handle and a C string.
                    let found = unsafe { dlsym(handle, c.as_ptr()) };
                    if found.is_null() {
                        return Err(last_error(concat!("indexstore_", $name)));
                    }
                    // SAFETY: the symbol is the function of that name in
                    // indexstore.h, whose signature the field spells.
                    unsafe { cast(found) }
                }};
            }
            Ok(Api {
                error_get_description: symbol!("error_get_description"),
                store_create: symbol!("store_create"),
                store_units_apply_f: symbol!("store_units_apply_f"),
                unit_reader_create: symbol!("unit_reader_create"),
                unit_reader_dispose: symbol!("unit_reader_dispose"),
                unit_reader_dependencies_apply_f: symbol!("unit_reader_dependencies_apply_f"),
                unit_dependency_get_kind: symbol!("unit_dependency_get_kind"),
                unit_dependency_get_filepath: symbol!("unit_dependency_get_filepath"),
                unit_dependency_get_name: symbol!("unit_dependency_get_name"),
                record_reader_create: symbol!("record_reader_create"),
                record_reader_dispose: symbol!("record_reader_dispose"),
                record_reader_occurrences_apply_f: symbol!("record_reader_occurrences_apply_f"),
                occurrence_get_symbol: symbol!("occurrence_get_symbol"),
                occurrence_get_roles: symbol!("occurrence_get_roles"),
                occurrence_get_line_col: symbol!("occurrence_get_line_col"),
                occurrence_relations_apply_f: symbol!("occurrence_relations_apply_f"),
                symbol_relation_get_roles: symbol!("symbol_relation_get_roles"),
                symbol_relation_get_symbol: symbol!("symbol_relation_get_symbol"),
                symbol_get_kind: symbol!("symbol_get_kind"),
                symbol_get_name: symbol!("symbol_get_name"),
                symbol_get_usr: symbol!("symbol_get_usr"),
            })
        }

        fn error(&self, error: Ptr, what: &str) -> String {
            if error.is_null() {
                return what.to_owned();
            }
            // SAFETY: an error the library gave; its description is a C
            // string it owns. The error is not disposed: a few bytes, once.
            let text = unsafe { (self.error_get_description)(error) };
            if text.is_null() {
                return what.to_owned();
            }
            // SAFETY: not null and NUL-terminated.
            let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
            format!("{what}: {text}")
        }

        fn symbol(&self, symbol: Ptr) -> Symbol {
            // SAFETY: a symbol the library gave in the call running now.
            unsafe {
                Symbol {
                    usr: (self.symbol_get_usr)(symbol).text(),
                    name: (self.symbol_get_name)(symbol).text(),
                    kind: (self.symbol_get_kind)(symbol),
                }
            }
        }
    }

    /// Calls `f` with each item an `*_apply_f` function gives.
    extern "C" fn each<T, F: FnMut(T) -> bool>(context: Ptr, item: T) -> bool {
        // SAFETY: `context` is the `&mut F` passed with this function.
        let f = unsafe { &mut *context.cast::<F>() };
        f(item)
    }

    /// The context and the function an `*_apply_f` function takes to
    /// call `f` with each item.
    fn callback<T, F: FnMut(T) -> bool>(f: &mut F) -> (Ptr, Applier<T>) {
        (std::ptr::from_mut(f).cast(), each::<T, F>)
    }

    pub fn read(store: &Path, root: &Path) -> Result<Vec<File>, String> {
        let api = Api::load(&library()?)?;
        let path = CString::new(store.as_os_str().as_encoded_bytes())
            .map_err(|_| format!("{}: a NUL in the path", store.display()))?;
        let mut error: Ptr = std::ptr::null_mut();
        // SAFETY: a C string and a place for the error.
        let handle = unsafe { (api.store_create)(path.as_ptr(), &raw mut error) };
        if handle.is_null() {
            return Err(api.error(error, &store.display().to_string()));
        }
        let mut units = Vec::new();
        let mut unit = |name: StrRef| {
            units.push(name.text());
            true
        };
        let (context, apply) = callback(&mut unit);
        // SAFETY: a store, and the closure as `each` reads it.
        unsafe {
            (api.store_units_apply_f)(handle, 0, context, apply);
        }
        // Records by name, each read once: units share them.
        let mut records: Vec<(String, PathBuf)> = Vec::new();
        let mut seen = HashSet::new();
        for name in units {
            let name = CString::new(name).map_err(|_| "a unit's name has a NUL".to_owned())?;
            // SAFETY: a store and a C string.
            let reader = unsafe { (api.unit_reader_create)(handle, name.as_ptr(), &raw mut error) };
            if reader.is_null() {
                return Err(api.error(error, "a unit of the store"));
            }
            let mut dependency = |dep: Ptr| {
                // SAFETY: a dependency of the reader being read.
                let (kind, file, record) = unsafe {
                    (
                        (api.unit_dependency_get_kind)(dep),
                        (api.unit_dependency_get_filepath)(dep).text(),
                        (api.unit_dependency_get_name)(dep).text(),
                    )
                };
                // INDEXSTORE_UNIT_DEPENDENCY_RECORD
                if kind == 2 && Path::new(&file).starts_with(root) && seen.insert(record.clone()) {
                    records.push((record, PathBuf::from(file)));
                }
                true
            };
            let (context, apply) = callback(&mut dependency);
            // SAFETY: a unit reader and the closure as `each` reads it.
            unsafe {
                (api.unit_reader_dependencies_apply_f)(reader, context, apply);
                (api.unit_reader_dispose)(reader);
            }
        }
        let mut files = Vec::new();
        for (record, path) in records {
            let name = CString::new(record).map_err(|_| "a record's name has a NUL".to_owned())?;
            // SAFETY: a store and a C string.
            let reader =
                unsafe { (api.record_reader_create)(handle, name.as_ptr(), &raw mut error) };
            if reader.is_null() {
                return Err(api.error(error, &path.display().to_string()));
            }
            let mut occurrences = Vec::new();
            let mut occurrence = |occ: Ptr| {
                let (mut line, mut column) = (0, 0);
                let mut relations = Vec::new();
                let mut relation = |rel: Ptr| {
                    // SAFETY: a relation of the occurrence being read.
                    let (roles, symbol) = unsafe {
                        (
                            (api.symbol_relation_get_roles)(rel),
                            (api.symbol_relation_get_symbol)(rel),
                        )
                    };
                    relations.push((roles, api.symbol(symbol)));
                    true
                };
                let (context, apply) = callback(&mut relation);
                // SAFETY: an occurrence of the record being read.
                let (symbol, roles) = unsafe {
                    (api.occurrence_get_line_col)(occ, &raw mut line, &raw mut column);
                    (api.occurrence_relations_apply_f)(occ, context, apply);
                    (
                        (api.occurrence_get_symbol)(occ),
                        (api.occurrence_get_roles)(occ),
                    )
                };
                occurrences.push(Occurrence {
                    symbol: api.symbol(symbol),
                    roles,
                    line,
                    column,
                    relations,
                });
                true
            };
            let (context, apply) = callback(&mut occurrence);
            // SAFETY: a record reader and the closure as `each` reads it.
            unsafe {
                (api.record_reader_occurrences_apply_f)(reader, context, apply);
                (api.record_reader_dispose)(reader);
            }
            files.push(File { path, occurrences });
        }
        Ok(files)
    }
}

/// Where a symbol is defined, from 1, and what holds it.
struct Def<'s> {
    file: &'s str,
    line: u32,
    /// The name without its argument labels: overloads share it.
    base: &'s str,
    kind: i32,
    implicit: bool,
    /// The type, extension or property it is a member or accessor of.
    parent: Option<&'s str>,
}

/// Kinds a call is made to or from: an accessor is a method, or a function
/// at the top of a file.
fn callable(kind: i32) -> bool {
    matches!(
        kind,
        kind::FUNCTION
            | kind::INSTANCE_METHOD
            | kind::CLASS_METHOD
            | kind::STATIC_METHOD
            | kind::CONSTRUCTOR
            | kind::DESTRUCTOR
    )
}

/// Where a name that starts at byte `at` ends: `` `default` `` counts its
/// backticks.
fn name_end(line: &str, at: usize) -> Option<usize> {
    let rest = line.get(at..)?;
    if let Some(quoted) = rest.strip_prefix('`') {
        return Some(at + 2 + quoted.find('`')?);
    }
    Some(
        at + rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len()),
    )
}

/// Like [`crate::compare`], for the records of an index store whose files
/// sit under `root`, read from there. A call in the store names the
/// function it is made from, so no bodies are needed; the build's own
/// folder, `.build`, is left out.
#[must_use]
pub fn compare(files: &[File], root: &Path, graph: &Graph) -> Score {
    let texts: HashMap<String, String> = files
        .iter()
        .filter_map(|f| {
            let rel = relative(&f.path, root)?;
            Some((rel, std::fs::read_to_string(&f.path).ok()?))
        })
        .collect();
    score(files, root, &texts, graph)
}

fn relative(path: &Path, root: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    (!rel.starts_with(".build")).then(|| rel.to_string_lossy().into_owned())
}

/// The store's definitions under the root, and the nodes they land on.
struct Places<'s, 'g> {
    defs: HashMap<&'s str, Def<'s>>,
    /// Symbols defined at two places: left out.
    twice: HashSet<&'s str>,
    /// An extension's members count as the type it extends.
    extends: HashMap<&'s str, &'s str>,
    nodes: Nodes<'g>,
    /// The graph gives overloads one node, at the first of them.
    first: HashMap<(&'s str, Option<&'s str>, &'s str), String>,
}

impl<'s, 'g> Places<'s, 'g> {
    fn new(files: &'s [File], rels: &'s [Option<String>], graph: &'g Graph) -> Self {
        let mut places = Places {
            defs: HashMap::new(),
            twice: HashSet::new(),
            extends: HashMap::new(),
            nodes: Nodes::new(graph),
            first: HashMap::new(),
        };
        for (f, rel) in files.iter().zip(rels) {
            let Some(rel) = rel else { continue };
            for occ in &f.occurrences {
                places.add(rel, occ);
            }
        }
        for def in places.defs.values().filter(|d| callable(d.kind)) {
            if let Some(node) = places.own(def) {
                places
                    .first
                    .entry((def.file, def.parent, def.base))
                    .or_insert(node);
            }
        }
        places
    }

    fn add(&mut self, rel: &'s str, occ: &'s Occurrence) {
        for (roles, s) in &occ.relations {
            if roles & role::EXTENDED_BY != 0 {
                self.extends.insert(&s.usr, &occ.symbol.usr);
            }
        }
        if occ.roles & role::DEFINITION == 0 {
            return;
        }
        let name = occ.symbol.name.as_str();
        let def = Def {
            file: rel,
            line: occ.line,
            base: name.split_once('(').map_or(name, |(base, _)| base),
            kind: occ.symbol.kind,
            implicit: occ.roles & role::IMPLICIT != 0,
            parent: occ
                .relations
                .iter()
                .find(|(roles, _)| roles & (role::CHILD_OF | role::ACCESSOR_OF) != 0)
                .map(|(_, s)| s.usr.as_str()),
        };
        if let Some(seen) = self.defs.get(occ.symbol.usr.as_str())
            && (seen.file, seen.line) != (rel, occ.line)
        {
            self.twice.insert(&occ.symbol.usr);
        }
        self.defs.entry(&occ.symbol.usr).or_insert(def);
    }

    fn own(&self, def: &Def) -> Option<String> {
        self.nodes.at(def.file, i32::try_from(def.line).ok()? - 1)
    }

    fn at(&self, usr: &str) -> Option<String> {
        let def = self.defs.get(usr)?;
        self.own(def).or_else(|| {
            callable(def.kind)
                .then(|| self.first.get(&(def.file, def.parent, def.base)).cloned())
                .flatten()
        })
    }

    /// The graph links `Foo(…)` to the type: a constructor without a node
    /// of its own is called as its type.
    fn callee(&self, usr: &str) -> Option<String> {
        self.at(usr).or_else(|| {
            let def = self.defs.get(usr)?;
            let ty = def.parent.filter(|_| def.kind == kind::CONSTRUCTOR)?;
            self.at(ty).or_else(|| self.at(self.extends.get(ty)?))
        })
    }

    /// The node that holds calls made from `usr`, and whether it is the
    /// type around it: a property's initializer or accessor, or an
    /// initializer, has no node, and the graph puts its calls in the type.
    fn holder(&self, usr: &str) -> Option<(String, bool)> {
        if let Some(node) = self.at(usr) {
            return Some((node, false));
        }
        let mut up = self.defs.get(usr)?.parent;
        while let Some(usr) = up {
            if let Some(node) = self.at(usr) {
                return Some((node, true));
            }
            up = self.defs.get(usr)?.parent;
        }
        None
    }

    fn place(&self, usr: &str) -> (String, i32) {
        self.defs.get(usr).map_or_else(
            || (String::new(), -1),
            |d| (d.file.to_owned(), i32::try_from(d.line).unwrap_or(0) - 1),
        )
    }
}

/// A call the store lists is one in the text too: a name followed by `(`
/// or a closure, not a property read through its getter. The store marks
/// both implicit, the getter and `@Option(…) var x = 1`, which calls the
/// wrapper's `init` with `x`'s value added.
fn called(occ: &Occurrence, lines: &[&str]) -> bool {
    let row = usize::try_from(occ.line).unwrap_or(0).wrapping_sub(1);
    lines.get(row).is_some_and(|line| {
        let start = usize::try_from(occ.column).unwrap_or(0).saturating_sub(1);
        name_end(line, start).is_some_and(|end| {
            is_call(line, end, PositionEncoding::UTF8CodeUnitOffsetFromLineStart)
        })
    })
}

/// The function a call is made from; code at the top of `main.swift` is
/// made from none.
fn caller(occ: &Occurrence) -> Option<&str> {
    [role::CALLED_BY, role::CONTAINED_BY]
        .iter()
        .find_map(|want| {
            occ.relations
                .iter()
                .find(|(roles, _)| roles & want != 0)
                .map(|(_, s)| s.usr.as_str())
        })
}

fn score(files: &[File], root: &Path, texts: &HashMap<String, String>, graph: &Graph) -> Score {
    let rels: Vec<Option<String>> = files.iter().map(|f| relative(&f.path, root)).collect();
    let places = Places::new(files, &rels, graph);
    let mut score = Score {
        duplicates: places.twice.len(),
        ..Score::default()
    };
    let ambiguous: HashSet<String> = places.twice.iter().filter_map(|u| places.at(u)).collect();
    let mut lifted = Lifted::default();
    for (f, rel) in files.iter().zip(&rels) {
        let Some(rel) = rel else { continue };
        let lines: Vec<&str> = texts
            .get(rel)
            .map_or_else(Vec::new, |t| t.lines().collect());
        for occ in &f.occurrences {
            let usr = occ.symbol.usr.as_str();
            if occ.roles & role::CALL == 0
                || occ.roles & role::DEFINITION != 0
                || !places.defs.get(usr).is_some_and(|d| callable(d.kind))
            {
                continue;
            }
            if !called(occ, &lines) {
                *score.unmapped.entry("not a call").or_default() += 1;
                continue;
            }
            let Some(holder) = caller(occ) else { continue };
            let a = places.holder(holder).map(|(node, around)| {
                if around {
                    score.in_type += 1;
                    lifted.nodes.insert(node.clone());
                    lifted
                        .sites
                        .insert((rel.clone(), i32::try_from(occ.line).unwrap_or(0)));
                }
                node
            });
            let b = places.callee(usr);
            if [&a, &b]
                .iter()
                .any(|n| n.as_ref().is_some_and(|id| ambiguous.contains(id)))
            {
                continue;
            }
            match (a, b) {
                (Some(a), Some(b)) if a != b => {
                    let at = format!("{rel}:{}", occ.line);
                    score.place.entry((a.clone(), b.clone())).or_insert(at);
                    score.truth.insert((a, b));
                }
                (None, _) => score.unplaced("caller", holder, &places.place(holder)),
                (_, None) => score.unplaced("callee", usr, &places.place(usr)),
                _ => *score.unmapped.entry("self").or_default() += 1,
            }
        }
    }
    let callees: HashSet<String> = (places.defs.iter())
        .filter(|(usr, d)| callable(d.kind) && !places.twice.contains(*usr))
        .filter_map(|(usr, _)| places.callee(usr))
        .collect();
    let holders: HashSet<String> = (places.defs.iter())
        .filter(|(_, d)| callable(d.kind) && !d.implicit)
        .filter_map(|(usr, _)| places.at(usr))
        .collect();
    let covered: HashSet<String> = rels.into_iter().flatten().collect();
    score.add_ours(graph_pairs(
        &covered,
        graph,
        &callees,
        &holders,
        &lifted,
        &ambiguous,
        crate::What::Calls,
    ));
    score
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    use loomgraph::graph::{Edge, Graph, Node};

    use super::{File, Occurrence, Symbol, kind, role, score};

    const TEXT: &str = "struct Point {
    func moved() -> Point { Point() }
    func moved(by: Int) -> Point { scale() }
    func scale() -> Point { self }
}
final class Store {
    let start = Point()
    init() { _ = start.moved() }
}";

    fn sym(usr: &str, kind: i32) -> Symbol {
        Symbol {
            usr: usr.to_owned(),
            name: usr.to_owned(),
            kind,
        }
    }

    fn occ(
        symbol: Symbol,
        roles: u64,
        (line, column): (u32, u32),
        held: &[(u64, Symbol)],
    ) -> Occurrence {
        Occurrence {
            symbol,
            roles,
            line,
            column,
            relations: held.to_vec(),
        }
    }

    fn node(name: &str, kind: &str, line: u32) -> Node {
        Node {
            id: format!("a.swift::{name}"),
            label: name.to_owned(),
            kind: kind.to_owned(),
            file: "a.swift".to_owned(),
            line,
            words: vec![],
        }
    }

    fn calls(from: &str, to: &str, line: u32) -> Edge {
        Edge {
            source: format!("a.swift::{from}"),
            target: format!("a.swift::{to}"),
            relation: "calls".to_owned(),
            file: "a.swift".to_owned(),
            line,
            via: None,
        }
    }

    /// An overload holds calls as the first, a constructor without a node
    /// is its type, and a call in a property's initializer or in `init` is
    /// the type's, on that line only. Of the implicit calls, the one written
    /// as a call counts and the getter does not.
    #[test]
    fn calls_land_on_the_nodes_the_graph_gives() {
        let point = sym("Point", kind::STRUCT);
        let made = sym("init()", kind::CONSTRUCTOR);
        let moved = sym("moved()", kind::INSTANCE_METHOD);
        let by = sym("moved(by:)", kind::INSTANCE_METHOD);
        let scale = sym("scale()", kind::INSTANCE_METHOD);
        let store = sym("Store", kind::CLASS);
        let start = sym("start", kind::INSTANCE_PROPERTY);
        let get = sym("getter:start", kind::INSTANCE_METHOD);
        let init = sym("Store.init()", kind::CONSTRUCTOR);
        let def = role::DEFINITION;
        let call = role::CALL;
        let child = |s: &Symbol| [(role::CHILD_OF, s.clone())];
        let from = |s: &Symbol| [(role::CALLED_BY | role::CONTAINED_BY, s.clone())];
        let file = File {
            path: PathBuf::from("/p/a.swift"),
            occurrences: vec![
                occ(point.clone(), def, (1, 8), &[]),
                occ(made.clone(), def | role::IMPLICIT, (1, 8), &child(&point)),
                occ(moved.clone(), def, (2, 10), &child(&point)),
                occ(made.clone(), call, (2, 29), &from(&moved)),
                occ(by.clone(), def, (3, 10), &child(&point)),
                occ(scale.clone(), call, (3, 36), &from(&by)),
                occ(scale.clone(), def, (4, 10), &child(&point)),
                occ(store.clone(), def, (6, 13), &[]),
                occ(start.clone(), def, (7, 9), &child(&store)),
                occ(
                    get.clone(),
                    def | role::IMPLICIT,
                    (7, 9),
                    &[(role::ACCESSOR_OF, start.clone())],
                ),
                // As the store marks `@Point() var start = …`.
                occ(
                    made.clone(),
                    call | role::IMPLICIT,
                    (7, 17),
                    &[(role::CONTAINED_BY, start.clone())],
                ),
                occ(init.clone(), def, (8, 5), &child(&store)),
                occ(get.clone(), call | role::IMPLICIT, (8, 18), &from(&init)),
                occ(moved.clone(), call, (8, 24), &from(&init)),
            ],
        };
        let graph = Graph {
            format: 1,
            nodes: vec![
                node("Point", "type", 1),
                node("Point::moved", "method", 2),
                node("Point::scale", "method", 4),
                node("Store", "type", 6),
            ],
            edges: vec![
                calls("Point::moved", "Point", 2),
                calls("Point::moved", "Point::scale", 3),
                calls("Store", "Point", 7),
                calls("Store", "Point::moved", 8),
                calls("Store", "Point::scale", 9),
            ],
        };
        let texts = HashMap::from([("a.swift".to_owned(), TEXT.to_owned())]);
        let got = score(&[file], Path::new("/p"), &texts, &graph);
        let pair = |a: &str, b: &str| (format!("a.swift::{a}"), format!("a.swift::{b}"));
        let want = [
            pair("Point::moved", "Point"),
            pair("Point::moved", "Point::scale"),
            pair("Store", "Point"),
            pair("Store", "Point::moved"),
        ];
        assert_eq!(got.truth.iter().cloned().collect::<Vec<_>>(), want);
        assert_eq!(got.ours.iter().cloned().collect::<Vec<_>>(), want);
        assert_eq!(got.in_type, 2);
        assert_eq!(got.unmapped.get("not a call"), Some(&1));
    }
}
