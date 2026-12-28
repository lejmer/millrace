//! Exhaustive ordered matches. Each successful arm leaves the common
//! result block. A flat sequence of tests keeps the IR depth independent
//! of the number of cases.
use super::{Action, B, Builder, Checked, E, K, Node, Op, Slot, T, Token, V, YieldTarget, expr, issue, marker};
use std::collections::BTreeSet;

impl<'a> Builder<'_, 'a> {
    fn variant_pattern(&mut self, pattern: Node<'a>, ty: &T) -> Checked<Option<(u32, V)>> {
        if marker(pattern, Token::Wildcard) {
            return Ok(None);
        }

        if ty == &T::Bool {
            return match pattern.parts().next().and_then(|n| n.token_kind()) {
                Some(Token::True) => Ok(Some((1, V::Bool(true)))),
                Some(Token::False) => Ok(Some((0, V::Bool(false)))),
                _ => Err(issue(pattern, E::TypeMismatch)),
            };
        }

        let path = crate::index::path(pattern.child(K::Path).ok_or_else(|| issue(pattern, E::TypeMismatch))?);

        let (owner, label) = path.rsplit_once('.').ok_or_else(|| issue(pattern, E::Unknown))?;

        let symbol = self.symbol(pattern, owner)?;
        let identity = self.world.types.instantiate(&symbol, vec![], pattern)?;

        let T::Enum(e) = &identity else {
            return Err(issue(pattern, E::TypeMismatch));
        };

        if ty != &identity {
            return Err(issue(pattern, E::TypeMismatch));
        }

        let v = e.variants.get(label).ok_or_else(|| issue(pattern, E::Unknown))?;

        Ok(Some((v.code, V::Variant(v.clone()))))
    }

    pub(super) fn match_value(&mut self, node: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let input = self.value(expr(node)?, None)?;
        let ty = self.ty(input).clone();

        let size = match &ty {
            T::Enum(e) => e.variants.len(),
            T::Bool => 2,
            _ => return Err(issue(node, E::TypeMismatch)),
        };

        let start = self.f.body.len();
        let outer = self.yielding.replace(YieldTarget { expected: want.cloned(), result: None });
        let mut covered = BTreeSet::new();
        let mut complete = false;

        for arm in node.parts().filter(|n| n.kind() == K::Case) {
            let pattern = arm.child(K::Pattern).ok_or_else(|| issue(arm, E::Missing))?;
            let code = self.variant_pattern(pattern, &ty)?;

            if complete || code.as_ref().is_some_and(|(v, _)| covered.contains(v)) {
                return Err(issue(pattern, E::Unexpected));
            }

            let before = self.f.body.len();

            let guard = if marker(arm, Token::When) {
                let test = self.expect(expr(arm)?, &T::Bool)?;

                let literal = match self.f.body[before..].last().map(|s| &s.action) {
                    Some(Action::Set(slot, Op::Literal(V::Bool(b)))) if *slot == test => Some(*b),
                    _ => None,
                };

                if literal == Some(false) {
                    return Err(issue(arm, E::Unexpected));
                }

                (literal != Some(true)).then_some(test)
            } else {
                None
            };

            let mut selected = self.f.body.split_off(before);

            if guard.is_none() {
                if let Some((v, _)) = code {
                    covered.insert(v);
                    complete = covered.len() == size;
                } else {
                    complete = true;
                }
            }

            let block = arm.child(K::Block).ok_or_else(|| issue(arm, E::Missing))?;

            if !self.block(block)? {
                return Err(issue(block, E::Missing));
            }

            let body = self.f.body.split_off(before);

            if let Some(test) = guard {
                self.push(arm, Action::If { test, yes: body, no: vec![] });
                selected.extend(self.f.body.drain(before..));
            } else {
                selected.extend(body);
            }

            if let Some((_, literal)) = code.filter(|_| !complete) {
                let expected = self.emit(pattern, ty.clone(), Op::Literal(literal));
                let test = self.apply(pattern, B::Eq, &[input, expected])?;

                self.push(arm, Action::If { test, yes: selected, no: vec![] });
            } else {
                self.f.body.extend(selected);
            }
        }

        if !complete {
            return Err(issue(node, E::Missing));
        }

        self.end_block(node, start, outer)
    }
}
