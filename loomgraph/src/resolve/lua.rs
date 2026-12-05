//! Lua: calls through tables, and `require`.

use std::collections::BTreeSet;

use super::{Binding, Resolver, Target, one};
use crate::extract::{Call, DefKind, Import, Receiver};
use crate::graph::Via;

impl Resolver<'_> {
    /// A Lua call. `f()` lands on a function outside any table: the file's,
    /// then a global one of a file it requires, of its folder, of the tree.
    /// `T.f()` and `T:f()` land on a function of table `T`: the file's own,
    /// the module a `require` binds to `T`, or a global table's. A call
    /// through any other value is not followed: Lua declares no types.
    pub(super) fn lua_call(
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

    /// Whether the Lua definition at `c` is a function of a table, not one
    /// nested in another function.
    fn in_table(&self, c: usize) -> bool {
        let owners = &self.def(c).owners;
        !owners.is_empty()
            && self.local[self.defs[c].file]
                .get(&owners.join("::"))
                .is_some_and(|&o| self.def(o).kind.is_type())
    }

    /// `require("app.util")`: the one file in the tree whose path ends in
    /// `app/util.lua` or `app/util/init.lua`. A standard library is
    /// nowhere; another module is outside the tree.
    pub(super) fn lua_require(&self, i: &Import) -> Binding {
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
}
