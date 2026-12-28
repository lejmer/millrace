//! One cursor per traversal. Keep the step call in the loop header so
//! early exits cannot demand a subsequent item, even on a nested traversal.
use super::{Action, Builder, Checked, E, K, Node, Op, Slot, T, issue, name};
use millrace_symbols::known;

struct IteratorParts {
    start: T,
    callback: T,
    output: T,
    step: T,
    item_ty: T,
}

impl<'a> Builder<'_, 'a> {
    fn iterator_parts(&mut self, n: Node<'a>, seq: Slot) -> Checked<IteratorParts> {
        let source = self.ty(seq).clone();
        let invalid = || issue(n, E::TypeMismatch);

        let (state_ty, item_ty) = known::iteration(&source).ok_or_else(invalid)?;

        let (_, iterator) = self.fields(&source, n)?;

        let [(initial, start, _), (next, callback, _)] = iterator.as_slice() else {
            return Err(invalid());
        };

        let T::Callable(params, output) = callback else {
            return Err(invalid());
        };

        let T::Nullable(step) = &**output else {
            return Err(invalid());
        };

        let (_, fields) = self.fields(step, n)?;

        if initial.as_ref() != "initial"
            || next.as_ref() != "next"
            || state_ty != start
            || !matches!(params.as_ref(), [(label, ty, true)] if label.as_ref()=="state" && ty==start)
            || !known::step(step, state_ty, item_ty)
            || !matches!(fields.as_slice(), [(s, a, _), (i, b, _)]
                if s.as_ref()=="state" && a==start && i.as_ref()=="item" && b==item_ty)
        {
            return Err(invalid());
        }

        Ok(IteratorParts {
            start: start.clone(),
            callback: callback.clone(),
            output: (**output).clone(),
            step: (**step).clone(),
            item_ty: item_ty.clone(),
        })
    }

    pub(super) fn materialize(&mut self, n: Node<'a>, seq: Slot, sorted: bool) -> Checked<Slot> {
        self.iterator_parts(n, seq)?;

        let op = if sorted {
            super::B::Sort
        } else {
            super::B::Collect
        };

        self.apply(n, op, &[seq])
    }

    pub(super) fn unfold(&mut self, n: Node<'a>, seq: Slot) -> Checked<()> {
        let invalid = || issue(n, E::TypeMismatch);
        let IteratorParts { start, callback, output, step, item_ty } = self.iterator_parts(n, seq)?;

        let cursor = self.emit(n, start, Op::Field(seq, 0));
        let callee = self.emit(n, callback, Op::Field(seq, 1));
        let begin = self.f.body.len();
        let result = self.emit(n, output, Op::Call { callee, arguments: Box::new([cursor]) });
        let test = self.emit(n, T::Bool, Op::Present(result));
        let prefix = self.f.body.len() - begin;

        let pair = self.emit(n, step, Op::Payload(result));

        self.push(n, Action::Set(cursor, Op::Field(pair, 0)));

        let item = self.emit(n, item_ty, Op::Field(pair, 1));

        self.bind(n, item, false)?;
        self.block(n.child(K::Block).ok_or_else(invalid)?)?;
        self.scope.remove(name(n)?);

        let body = self.f.body.split_off(begin);

        self.push(n, Action::While { test, prefix, body });

        Ok(())
    }
}
