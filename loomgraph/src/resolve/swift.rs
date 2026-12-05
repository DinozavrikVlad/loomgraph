//! Swift: `self.init(…)`, the methods an extension adds to a type outside
//! the tree, and the type a context expects of `.f(…)`.

use std::collections::BTreeSet;

use super::{Binding, Expect, Resolver, Through, fits};
use crate::extract::{Call, Context, DefKind, Param, Receiver};
use crate::lang::Lang;

impl Resolver<'_> {
    /// Swift's `self.init(…)` and `Self(…)`, which an initializer or a
    /// static method of the type calls: the graph counts an initializer as
    /// its type, as it does `Foo(…)`.
    pub(super) fn delegated(&self, fi: usize, call: &Call, imported: &BTreeSet<usize>) -> Through {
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
    pub(super) fn outside_extension(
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
    pub(super) fn outside_methods(&self, ty: Option<&str>, all: &[usize]) -> Vec<usize> {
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

    /// The type Swift's `.f(…)` is a member of: the one its context
    /// expects, written with the names of `file`.
    pub(super) fn expected(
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
    pub(super) fn type_def(
        &self,
        fi: usize,
        ty: &str,
        imported: &BTreeSet<usize>,
    ) -> Option<usize> {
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
}
