//! Terraform: the names a module's files share, and `module` blocks.

use super::{Binding, Resolver, Target, dir_of, join, normalize, one};
use crate::extract::{Call, Import};
use crate::graph::Via;
use crate::lang::Lang;

impl Resolver<'_> {
    /// A Terraform reference: a name of the module, the folder the file is
    /// in; `module.network.subnet_id`, the output of the module's own
    /// folder that a `module` block's `source` names.
    pub(super) fn hcl_read(&self, fi: usize, read: &Call) -> Option<(usize, Via)> {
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
    pub(super) fn hcl_module(&self, path: &str, i: &Import) -> Binding {
        let target = normalize(&join(dir_of(path), &i.path))
            .filter(|dir| self.by_dir.contains_key(dir.as_str()))
            .map_or(Target::Nowhere, |dir| Target::Package(format!("{dir}/")));
        Binding {
            alias: i.alias.clone(),
            target,
            ..Binding::default()
        }
    }
}
