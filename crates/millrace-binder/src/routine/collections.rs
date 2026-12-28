use super::call::order;
use super::{B, Builder, Checked, E, Node, Slot, T, issue, name};
use millrace_expression_ir::routine::CollectionOp as C;
use millrace_symbols::{
    Domain,
    known::{self, Operation as O},
};

impl<'a> Builder<'_, 'a> {
    pub(super) fn collection_method(&mut self, member: Node<'a>, list: Node<'a>, receiver: Slot) -> Checked<Slot> {
        let ty = self.ty(receiver).clone();
        let kind = known::collection(&ty).ok_or_else(|| issue(member, E::TypeMismatch))?;

        let method = known::method(kind.name, name(member)?, &self.inst.symbol.module)
            .ok_or_else(|| issue(member, E::Unknown))?;

        let op = match method.operation {
            O::Put => C::Put,
            O::Include => C::Include,
            O::Get => C::Get,
            O::MapProbe | O::SetProbe => C::Probe,
            O::MapKey | O::SetKey => C::KeyAt,
            O::MapValue => C::ValueAt,
            O::MapCount | O::SetCount => C::Count,
            O::MapContains | O::SetContains => C::Contains,
            O::MapRemove | O::SetRemove => C::Remove,
            _ => return Err(issue(member, E::InvalidCall)),
        };

        let ordered = order(list, method.parameters)?;
        let builtin = B::Collection(op);

        if ordered.len() + 1 != builtin.arity() || method.parameters.len() != ordered.len() {
            return Err(issue(list, E::InvalidCall));
        }

        let mut slots = [receiver; 3];
        let index = T::number(Domain::Int);

        for (i, expr) in ordered {
            let expected = match op {
                C::Probe => &T::Sequence(kind.key.clone().into()),
                C::KeyAt | C::ValueAt => &index,
                C::Put if i == 1 => kind.value.ok_or_else(|| issue(expr, E::InvalidCall))?,
                _ => kind.key,
            };

            slots[i + 1] = self.expect(expr, expected)?;
        }

        self.apply(list, builtin, &slots[..builtin.arity()])
    }
}
