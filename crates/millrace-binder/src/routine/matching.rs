//! Exhaustive ordered matches. Each successful arm leaves the common
//! result block. A flat sequence of tests keeps the IR depth independent
//! of the number of cases.
use super::{Action, B, Builder, Checked, E, K, Node, Op, Slot, T, Token, V, YieldTarget, expr, issue, marker};
use std::collections::BTreeSet;

fn binding(pattern: Node<'_>) -> Option<Node<'_>> {
    pattern.child(K::Path).filter(|p| p.significant().count() == 1)
}

impl<'a> Builder<'_, 'a> {
    fn variant_pattern(&mut self, pattern: Node<'a>, ty: &T) -> Checked<Option<(usize, V)>> {
        if marker(pattern, Token::Wildcard) || binding(pattern).is_some() {
            return Ok(None);
        }

        if ty == &T::Bool {
            return match pattern.parts().filter_map(|n| n.token_kind()).find(|t| *t != Token::Question) {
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

        let payload = match &ty {
            T::Nullable(inner) => inner.as_ref(),
            _ => &ty,
        };

        let size = match payload {
            T::Enum(e) => e.variants.len(),
            T::Bool => 2,
            _ => 1,
        };

        let start = self.f.body.len();

        self.yielding.push(YieldTarget { expected: want.cloned(), result: None });

        let mut covered = BTreeSet::new();
        let mut absent_covered = !matches!(ty, T::Nullable(_));
        let mut all_present = false;
        let mut complete = false;

        for arm in node.parts().filter(|n| n.kind() == K::Case) {
            let pattern = arm.child(K::Pattern).ok_or_else(|| issue(arm, E::Missing))?;
            let present = marker(pattern, Token::Question);
            let absent = marker(pattern, Token::NoneLiteral);

            if present && absent || (present || absent) && !matches!(ty, T::Nullable(_)) {
                return Err(issue(pattern, E::TypeMismatch));
            }

            let code = if absent {
                None
            } else {
                self.variant_pattern(
                    pattern,
                    if present {
                        payload
                    } else {
                        &ty
                    },
                )?
            };

            let any = !present && !absent && code.is_none();

            if complete
                || absent && absent_covered
                || !absent && !any && all_present
                || code.as_ref().is_some_and(|(v, _)| covered.contains(v))
            {
                return Err(issue(pattern, E::Unexpected));
            }

            let conditional_presence = present && !absent_covered || absent && !all_present;
            let presence = conditional_presence.then(|| self.emit(pattern, T::Bool, Op::Present(input)));
            let branch = self.f.body.len();

            let subject = if present && (code.is_some() || binding(pattern).is_some()) {
                self.emit(pattern, payload.clone(), Op::Payload(input))
            } else {
                input
            };

            if let Some(local) = binding(pattern) {
                self.bind(local, subject, false)?;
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

            let final_value = code.is_some() && covered.len() + 1 == size;

            if guard.is_none() {
                if absent || any {
                    absent_covered = true;
                }

                if !absent {
                    if let Some((v, _)) = code {
                        covered.insert(v);
                        all_present = covered.len() == size;
                    } else {
                        all_present = true;
                    }
                }

                complete = absent_covered && all_present;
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

            if let Some((_, literal)) = code.filter(|_| !final_value) {
                let expected = self.emit(pattern, payload.clone(), Op::Literal(literal));
                let test = self.apply(pattern, B::Eq, &[subject, expected])?;

                self.push(arm, Action::If { test, yes: selected, no: vec![] });
            } else {
                self.f.body.extend(selected);
            }

            if let Some(local) = binding(pattern) {
                self.scope.remove(super::name(local)?);
            }

            if let Some(test) = presence {
                let body = self.f.body.split_off(branch);

                let (yes, no) = if present {
                    (body, vec![])
                } else {
                    (vec![], body)
                };

                self.push(pattern, Action::If { test, yes, no });
            }
        }

        if !complete {
            return Err(issue(node, E::Missing));
        }

        self.end_block(node, start)
    }
}
