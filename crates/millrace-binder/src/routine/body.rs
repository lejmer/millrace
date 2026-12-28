use super::{
    Action, B, Builder, Checked, D, E, K, LocalSymbol, Node, Op, Slot, Statement, T, Token, expr, is_expr, issue,
    marker, name, params,
};
use millrace_symbols::LocalScope;

impl<'a> Builder<'_, 'a> {
    pub(super) fn obligations(&mut self, n: Node<'a>, post: bool) -> Checked<()> {
        self.obligations_at(n, post, 0)
    }

    fn obligations_at(&mut self, n: Node<'a>, post: bool, mut guard_index: usize) -> Checked<()> {
        let allow_return = std::mem::take(&mut self.allow_return);
        let yielding = std::mem::take(&mut self.yielding);

        for c in n.parts().filter(|x| matches!(x.kind(), K::Guard | K::Contract)) {
            let guard = if c.kind() == K::Guard {
                // F4 samples each guard in the entry environment, even for postconditions.
                let slot = if let Some(first) = self.guard_base {
                    self.emit(c, T::Bool, Op::Constant(first + guard_index))
                } else if post {
                    self.guards[guard_index]
                } else {
                    let slot = self.expect(expr(c)?, &T::Bool)?;

                    self.guards.push(slot);

                    slot
                };

                guard_index += 1;

                Some(slot)
            } else {
                None
            };

            let start = self.f.body.len();

            for clause in c
                .parts()
                .filter(|x| x.kind() == K::Contract)
                .chain((c.kind() == K::Contract).then_some(c))
            {
                if marker(clause, Token::Ensures) != post {
                    continue;
                }

                for e in clause.parts().filter(|x| is_expr(*x)) {
                    if self.information(e, guard, marker(clause, Token::Static))? {
                        continue;
                    }

                    let test = self.expect(e, &T::Bool)?;

                    self.push(e, Action::Assert(test, marker(clause, Token::Static)))
                }
            }

            if let Some(test) = guard {
                let yes = self.f.body.split_off(start);

                if yes.is_empty() {
                    continue;
                }

                self.push(c, Action::If { test, yes, no: vec![] })
            }
        }

        self.allow_return = allow_return;
        self.yielding = yielding;

        Ok(())
    }

    /// A named output can share a value with a separately contracted
    /// definition. Each declaration owns its own entry guard slots.
    pub(super) fn member_entry(&mut self, decl: Node<'a>, value: Node<'a>) -> Checked<usize> {
        if value.span() != decl.span() {
            self.obligations(value, false)?;
        }

        let offset = self.guards.len();

        self.obligations(decl, false)?;

        Ok(offset)
    }

    pub(super) fn member_exit(&mut self, decl: Node<'a>, value: Node<'a>, slot: Slot, offset: usize) -> Checked<()> {
        if matches!(decl.kind(), K::Output | K::Definition) {
            self.scope.insert("result".into(), LocalSymbol { slot, mutable: false });

            if value.span() != decl.span() {
                self.obligations(value, true)?;
            }

            self.obligations_at(decl, true, offset)?;
        }

        Ok(())
    }

    pub(super) fn finish(&mut self, n: Node<'a>) -> Checked<()> {
        let result = self.f.result.clone();
        let slot = self.expect(n, &result)?;

        self.return_slot(n, slot)
    }

    pub(super) fn return_slot(&mut self, n: Node<'a>, slot: Slot) -> Checked<()> {
        let source = self.inst.source;

        if let Some(t) = source.child(K::Type) {
            self.quantity(t, slot)?;
        }

        if source.parts().any(|c| {
            c.kind() == K::Contract && marker(c, Token::Ensures)
                || c.kind() == K::Guard && c.parts().any(|p| marker(p, Token::Ensures))
        }) {
            let previous = std::mem::take(&mut self.scope);

            self.receiver(source, None)?;

            for (i, p) in params(source).enumerate() {
                self.bind(p, i, false)?;
            }

            self.scope.insert("result".into(), LocalSymbol { slot, mutable: false });
            self.obligations(self.inst.source, true)?;
            self.scope = previous;
        }

        self.push(n, Action::Return(slot));

        Ok(())
    }

    pub(super) fn block_value(&mut self, n: Node<'a>, want: Option<&T>) -> Checked<Slot> {
        let start = self.f.body.len();

        self.yielding.push(super::YieldTarget { expected: want.cloned(), result: None });

        let exits = self.block(n.child(K::Block).ok_or_else(|| issue(n, E::Missing))?)?;

        if !exits {
            return Err(issue(n, E::Missing));
        }

        self.end_block(n, start)
    }

    pub(super) fn end_block(&mut self, n: Node<'a>, start: usize) -> Checked<Slot> {
        let target = self.yielding.pop().unwrap();

        let result = target
            .result
            .or_else(|| target.expected.map(|t| self.slot(t)))
            .ok_or_else(|| issue(n, E::Missing))?;

        let body = self.f.body.split_off(start);

        self.push(n, Action::Block { result, body });

        Ok(result)
    }

    fn yield_value(&mut self, stmt: Node<'a>) -> Checked<()> {
        let target = self.yielding.last().ok_or_else(|| issue(stmt, E::Unexpected))?;
        let dest = target.result;
        let expected = target.expected.clone();
        let e = expr(stmt)?;

        let value = if let Some(t) = expected {
            self.expect(e, &t)?
        } else {
            self.value(e, None)?
        };

        if dest.is_none() {
            let ty = self.ty(value).clone();
            let result = self.slot(ty.clone());

            *self.yielding.last_mut().unwrap() = super::YieldTarget { expected: Some(ty), result: Some(result) };
        }

        self.push(stmt, Action::Yield(value, 0));

        Ok(())
    }

    pub(super) fn block(&mut self, block: Node<'a>) -> Checked<bool> {
        let mut added = vec![];
        let mut returns = false;

        for stmt in block.parts().filter(|n| !n.kind().token()) {
            if returns {
                return Err(issue(stmt, E::Unexpected));
            }

            match stmt.kind() {
                K::Yield => {
                    self.yield_value(stmt)?;
                    returns = true;
                }
                K::Return if self.allow_return && self.defaults.is_empty() => {
                    self.finish(expr(stmt)?)?;

                    returns = true
                }
                K::Let => {
                    let initial = expr(stmt)?;

                    let value = if let Some(t) = stmt.child(K::Type) {
                        let ty = self.resolve(t)?;
                        let v = self.expect(initial, &ty)?;

                        self.quantity(t, v)?;

                        v
                    } else {
                        self.value(initial, None)?
                    };

                    let mutable = marker(stmt, Token::Mut);

                    let slot = if mutable || self.scope.values().any(|local| local.slot == value && local.mutable) {
                        self.emit(stmt, self.ty(value).clone(), Op::Copy(value))
                    } else {
                        value
                    };

                    if mutable && let Some(annotation) = stmt.child(K::Type) {
                        self.annotations.insert(slot, annotation);
                    }

                    self.bind(stmt, slot, mutable)?;

                    added.push(name(stmt)?)
                }
                K::Assign => {
                    let symbol = self.scope.get(name(stmt)?).copied().ok_or_else(|| issue(stmt, E::Unknown))?;

                    if !symbol.mutable {
                        return Err(issue(stmt, E::Inaccessible));
                    }

                    let dest = symbol.slot;
                    let ty = self.ty(dest).clone();

                    let op = stmt
                        .parts()
                        .nth(1)
                        .and_then(|t| t.token_kind())
                        .ok_or_else(|| issue(stmt, E::InvalidCall))?;

                    let rhs = expr(stmt)?;

                    let value = if op == Token::Assign {
                        self.expect(rhs, &ty)?
                    } else {
                        let op = match op {
                            Token::PlusAssign => B::Add,
                            Token::MinusAssign => B::Sub,
                            Token::StarAssign => B::Mul,
                            Token::SlashAssign => B::Div,
                            Token::AtAssign => B::Contract,
                            Token::PowerAssign => B::Pow,
                            Token::SolveAssign => B::Solve,
                            _ => return Err(issue(stmt, E::InvalidCall)),
                        };

                        let previous = if rhs.descendants().any(|v| v.kind() == K::Assign) {
                            self.emit(stmt, ty.clone(), Op::Copy(dest))
                        } else {
                            dest
                        };

                        let r = self.value(rhs, matches!(op, B::Add | B::Sub).then_some(&ty))?;
                        let v = self.apply(stmt, op, &[previous, r])?;

                        self.coerce(stmt, v, &ty)?
                    };

                    if let Some(&t) = self.annotations.get(&dest) {
                        self.quantity(t, value)?;
                    }

                    self.push(stmt, Action::Set(dest, Op::Copy(value)))
                }
                K::If => returns = self.branch(stmt)?,
                K::Loop => self.loop_body(stmt)?,
                _ => return Err(issue(stmt, E::Unexpected)),
            }
        }

        for k in added {
            self.scope.remove(k);
        }

        Ok(returns)
    }

    fn branch(&mut self, n: Node<'a>) -> Checked<bool> {
        let test = self.expect(expr(n)?, &T::Bool)?;
        let mut arms = n.parts().filter(|x| matches!(x.kind(), K::Block | K::If));

        let (yes, left) = self.arm(arms.next().unwrap())?;

        let (no, right) = if let Some(b) = arms.next() {
            self.arm(b)?
        } else {
            (vec![], false)
        };

        self.push(n, Action::If { test, yes, no });

        Ok(left && right)
    }

    fn arm(&mut self, n: Node<'a>) -> Checked<(Vec<Statement>, bool)> {
        let pos = self.f.body.len();

        let returns = if n.kind() == K::If {
            self.branch(n)?
        } else {
            self.block(n)?
        };

        Ok((self.f.body.split_off(pos), returns))
    }

    fn loop_body(&mut self, n: Node<'a>) -> Checked<()> {
        let input = expr(n)?;

        let (source, end, inclusive, ty) = if let Some(range) = n.child(K::Range) {
            let int = T::number(D::Int);
            let start = self.expect(input, &int)?;

            let start = if range.descendants().any(|v| v.kind() == K::Assign) {
                self.emit(input, int.clone(), Op::Copy(start))
            } else {
                start
            };

            let end = self.expect(expr(range)?, &int)?;

            (start, Some(end), marker(range, Token::RangeInclusive), int)
        } else {
            let seq = self.value(input, None)?;

            if matches!(self.ty(seq), T::Nominal(..)) {
                return self.unfold(n, seq);
            }

            let ty = match self.ty(seq) {
                T::Sequence(t) | T::Vector(t, _, _) if !matches!(&**t, T::Pattern(_)) => (**t).clone(),
                _ => return Err(issue(n, E::TypeMismatch)),
            };

            (seq, None, false, ty)
        };

        let snapshot = |b: &mut Self, i: Slot| b.emit(n, b.ty(i).clone(), Op::Copy(i));
        let source = snapshot(self, source);
        let end = end.map(|i| snapshot(self, i));
        let item = self.slot(ty);

        self.bind(n, item, false)?;

        let (body, _) = self.arm(n.child(K::Block).unwrap())?;

        self.scope.remove(name(n)?);
        self.push(n, Action::For { item, source, end, inclusive, body });

        Ok(())
    }

    pub(super) fn isolated(&mut self, scope: LocalScope, n: Node<'a>) -> Checked<()> {
        let key = self.inst.symbol.clone();

        if self.invariants.contains(&key) {
            return Err(issue(n, E::Cycle));
        }

        if self.invariants.len() >= 64 {
            return Err(issue(n, E::ResourceLimit));
        }

        self.invariants.push(key);

        let previous = std::mem::replace(&mut self.scope, scope);
        let r = self.obligations(n, false);

        self.scope = previous;
        self.invariants.pop();

        r
    }
}
