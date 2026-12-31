//! Retain named quantity obligations at every typed value boundary.
use super::{
    Action, B, Builder, Checked, D, E, Instance, K, LocalScope, LocalSymbol, N, Node, Op, Slot, Symbol, T, V, issue,
};

impl<'a> Builder<'_, 'a> {
    // Quantities erase to their representation after the declared boundary.
    pub(super) fn quantity(&mut self, annotation: Node<'a>, slot: Slot) -> Checked<()> {
        if let T::Nullable(inner) = self.ty(slot).clone() {
            let test = self.emit(annotation, T::Bool, Op::Present(slot));
            let start = self.f.body.len();
            let value = self.emit(annotation, (*inner).clone(), Op::Payload(slot));

            self.quantity(annotation, value)?;

            if self.f.body.len() == start + 1 {
                self.f.body.truncate(start - 1);
                self.f.slots.truncate(test);
            } else {
                let yes = self.f.body.split_off(start);

                self.push(annotation, Action::If { test, yes, no: vec![] });
            }

            return Ok(());
        }

        let element = match self.ty(slot) {
            T::Vector(elem, ..) | T::Matrix(elem, ..) => annotation
                .child(K::TypeArguments)
                .and_then(|list| list.child(K::Type))
                .map(|n| (n, elem.clone())),
            T::Sequence(elem) => annotation.child(K::Type).map(|n| (n, elem.clone())),
            T::Number(..) => None,
            _ => return Ok(()),
        };

        if let Some((t, element)) = element {
            let Some(path) = t.child(K::Path) else {
                return Ok(());
            };

            let Ok(key) = self.symbol(path, &crate::index::path(path)) else {
                return Ok(());
            };

            let Some(decl) = self.world.types.index.node(&key) else {
                return Ok(());
            };

            if decl.kind() != K::Alias && (decl.kind() != K::Quantity || decl.child(K::Contract).is_none()) {
                return Ok(());
            }

            if matches!(&*element, T::Pattern(_)) {
                let T::Vector(_, coordinates, _) = self.ty(slot).clone() else {
                    return Err(issue(t, E::TypeMismatch));
                };

                let labels = coordinates.labels().ok_or_else(|| issue(t, E::TypeMismatch))?;

                let axis = annotation
                    .child(K::TypeArguments)
                    .unwrap()
                    .parts()
                    .filter(|n| n.kind() == K::Type)
                    .nth(1)
                    .ok_or_else(|| issue(t, E::Missing))?;

                let name = crate::index::path(axis);
                let before = self.inst.env.get(&name).cloned();

                for (i, basis) in labels.iter().enumerate() {
                    self.inst.env.insert(name.clone(), T::Unit(basis.clone()));

                    let index = self.emit(t, T::number(D::Int), Op::Literal(V::Num(N::Int(i as i64))));
                    let part = self.apply(t, B::Index, &[slot, index])?;

                    self.quantity(t, part)?;
                }

                self.inst.env.remove(&name);

                if let Some(old) = before {
                    self.inst.env.insert(name, old);
                }
            } else {
                let item = self.slot((*element).clone());
                let start = self.f.body.len();

                self.quantity(t, item)?;

                let body = self.f.body.split_off(start);

                if !body.is_empty() {
                    self.push(
                        t,
                        Action::For {
                            item,
                            source: slot,
                            end: None,
                            inclusive: false,
                            body,
                        },
                    )
                }
            }

            return Ok(());
        }

        let Some(p) = annotation.child(K::Path) else {
            return Ok(());
        };

        let Ok(symbol) = self.symbol(p, &crate::index::path(p)) else {
            return Ok(());
        };

        let types = self.world.types.args(&self.inst.symbol.module, annotation, &self.inst.env)?;

        self.check_quantity(symbol, types, slot)
    }

    pub(super) fn check_quantity(&mut self, mut symbol: Symbol, mut actuals: Vec<T>, slot: Slot) -> Checked<()> {
        let mut visited = std::collections::BTreeSet::new();

        while visited.insert(symbol.clone()) {
            let Some(source) = self.world.types.index.node(&symbol) else {
                return Ok(());
            };

            if !matches!(source.kind(), K::Alias | K::Quantity) {
                return Ok(());
            }

            let env = self.world.types.parameters(&symbol.module, source, &mut actuals)?;

            if source.kind() == K::Quantity && source.child(K::Contract).is_some() {
                let inst = Instance {
                    source,
                    symbol: symbol.clone(),
                    env: env.clone(),
                    signature: self.ty(slot).clone(),
                };

                let scope = LocalScope::from([("value".into(), LocalSymbol { slot, mutable: false })]);
                let old = std::mem::replace(&mut self.inst, inst);

                self.isolated(scope, source)?;
                self.inst = old;
            }

            let Some(t) = source.child(K::Type) else {
                return Ok(());
            };

            let Some(p) = t.child(K::Path) else {
                return Ok(());
            };

            let key = crate::index::path(p);

            if env.contains_key(&key) {
                return Ok(());
            }

            let Some(next) = self.world.types.index.resolve(&symbol.module, &key) else {
                return Ok(());
            };

            actuals = self.world.types.args(&symbol.module, t, &env)?;
            symbol = next;
        }

        Err(issue(self.inst.source, E::Cycle))
    }
}
