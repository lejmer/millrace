//! Methods are ordinary specialised routines. Only lookup and the implicit
//! immutable receiver differ. The receiver occupies the last slot so source
//! parameter indices, defaults and contract checks are unchanged.
use super::{
    Builder, Checked, E, K, LocalSymbol, Node, Op, Parameters, Slot, Symbol, T, Token, V, World, issue, marker, name,
    params,
};
use std::iter::Peekable;

impl<'a> World<'a> {
    pub(super) fn method_environment(
        &mut self,
        module: &str,
        method: Node<'a>,
        actuals: &mut Vec<T>,
    ) -> Checked<Parameters> {
        let owner = method
            .parent()
            .filter(|n| n.kind() == K::Nominal)
            .ok_or_else(|| issue(method, E::TypeMismatch))?;

        let n = owner
            .child(K::GenericList)
            .map_or(0, |g| g.parts().filter(|n| n.kind() == K::Generic).count());

        if actuals.len() < n {
            return Err(issue(method, E::InvalidCall));
        }

        let mut method_args = actuals.split_off(n);
        let mut env = self.types.parameters(module, owner, actuals)?;

        let ty = self
            .types
            .instantiate(&Symbol::local(module, name(owner)?), actuals.clone(), method)?;

        if env.insert("Self".into(), ty).is_some() {
            return Err(issue(method, E::Duplicate));
        }

        for (k, v) in self.types.parameters(module, method, &mut method_args)? {
            if env.insert(k, v).is_some() {
                return Err(issue(method, E::Duplicate));
            }
        }

        actuals.extend(method_args);

        Ok(env)
    }
}

impl<'a> Builder<'_, 'a> {
    pub(super) fn receiver(&mut self, source: Node<'a>, supplied: Option<Slot>) -> Checked<()> {
        if source.kind() != K::Method {
            return Ok(());
        }

        if params(source).any(|p| name(p).ok() == Some("self")) {
            return Err(issue(source, E::Duplicate));
        }

        if !marker(source, Token::Static) {
            let slot = supplied.unwrap_or_else(|| self.f.parameters.len() - 1);

            self.scope.insert("self".into(), LocalSymbol { slot, mutable: false });
        }

        Ok(())
    }

    pub(super) fn lookup_method(&self, ty: &T, site: Node<'a>) -> Checked<Option<Symbol>> {
        let T::Nominal(id, ..) = ty else {
            return Ok(None);
        };

        Ok(self.world.types.index.method(id, name(site)?).cloned())
    }

    pub(super) fn method_call(
        &mut self,
        ty: &T,
        receiver: Option<Slot>,
        member: Node<'a>,
        parts: &mut Peekable<impl Iterator<Item = Node<'a>>>,
    ) -> Checked<Slot> {
        let T::Nominal(_, owner_args) = ty else {
            return Err(issue(member, E::TypeMismatch));
        };

        let symbol = self.lookup_method(ty, member)?.ok_or_else(|| issue(member, E::Unknown))?;
        let method = self.world.types.index.node(&symbol).ok_or_else(|| issue(member, E::Unknown))?;

        if marker(method, Token::Static) != receiver.is_none() {
            return Err(issue(member, E::InvalidCall));
        }

        let actuals = parts.next_if(|p| p.kind() == K::Specialise);

        let list = parts
            .next_if(|p| p.kind() == K::Arguments)
            .ok_or_else(|| issue(member, E::InvalidCall))?;

        let mut types = owner_args.to_vec();

        if let Some(args) = actuals {
            types.extend(self.world.types.args(&self.inst.symbol.module, args, &self.inst.env)?);
        } else if method.child(K::GenericList).is_some() {
            types.extend(self.infer(&symbol, method, Some(list), None, false)?);
        }

        let id = self.world.instance(symbol, types, member)?;
        let inst = self.world.entries[id].clone();

        let T::Callable(inputs, out) = inst.signature.clone() else {
            unreachable!()
        };

        let callee = self.emit(member, inst.signature.clone(), Op::Literal(V::Callable(self.world.first + id)));

        let arguments = if let Some(slot) = receiver {
            self.bind_arguments(list, &inputs, Some(inst), &[(inputs.len() - 1, slot)])?
        } else {
            self.bind_arguments(list, &inputs, Some(inst), &[])?
        };

        Ok(self.emit(list, (*out).clone(), Op::Call { callee, arguments }))
    }
}
