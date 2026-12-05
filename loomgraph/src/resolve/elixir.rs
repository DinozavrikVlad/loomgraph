//! Elixir: calls through modules and their aliases, and `alias` and `import`.

use std::collections::BTreeSet;

use super::{Binding, Resolver, Target, one};
use crate::extract::{Call, DefKind, Import, Receiver};
use crate::graph::Via;
use crate::lang::Lang;

impl Resolver<'_> {
    /// An Elixir call. `f()` lands on a function of the module it is in,
    /// then of a module the file imports; `Mod.f()` on a public function of
    /// `Mod`, read through the file's `alias`es and the modules nested in
    /// it, and `__MODULE__.f()` on one of its own module. A call through a
    /// variable is not followed.
    pub(super) fn elixir_call(
        &self,
        fi: usize,
        call: &Call,
        all: &[usize],
    ) -> Option<(usize, Via)> {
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
    pub(super) fn elixir_named(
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

    /// `alias App.Util.Strings`, `import App.Format`: the file that defines
    /// the module. A module of the standard library is nowhere; another is
    /// outside the tree.
    pub(super) fn elixir_import(&self, i: &Import) -> Binding {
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
