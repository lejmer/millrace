use super::call::order;
use super::{Action, B, Builder, Checked, E, K, Node, Op, Slot, T, V, issue, name};

impl<'a> Builder<'_, 'a> {
    pub(super) fn validate_row(&mut self, site: Node<'a>) -> Checked<()> {
        let ty = self.ty(0).clone();

        let (inst, fields) = self.fields(&ty, site)?;

        let slots: Vec<_> = fields
            .iter()
            .enumerate()
            .map(|(i, (_, ty, _))| self.emit(site, ty.clone(), Op::Field(0, i)))
            .collect();

        self.check_fields(inst, &fields, &slots)?;
        self.push(site, Action::Return(0));

        Ok(())
    }

    fn checked_rows(&mut self, site: Node<'a>, view: Slot) -> Checked<Slot> {
        let T::View(schema) = self.ty(view).clone() else {
            return Err(issue(site, E::TypeMismatch));
        };

        let T::Nominal(_, args) = &schema.payload else {
            return Ok(view);
        };

        let (inst, _) = self.fields(&schema.payload, site)?;

        if inst.source.kind() != K::Nominal || inst.source.child(K::Type).is_some() {
            return Ok(view);
        }

        let i = self
            .world
            .intern_instance(inst.source, inst.symbol, args.to_vec(), inst.env, site)?;

        let signature = self.world.entries[i].signature.clone();
        let callback = self.emit(site, signature, Op::Literal(V::Callable(self.world.first + i)));

        self.apply(site, B::Project, &[view, callback])
    }

    pub(super) fn view_method(&mut self, member: Node<'a>, list: Node<'a>, view: Slot) -> Checked<Slot> {
        let (op, labels): (B, &[(&str, bool)]) = match name(member)? {
            "known_at" => (B::KnownAt, &[("cutoff", true)]),
            "next_row" if &*self.inst.symbol.module == "std.observations" => (B::Advance, &[]),
            "stamp" if &*self.inst.symbol.module == "std.observations" => (B::Stamp, &[]),
            "current" if &*self.inst.symbol.module == "std.observations" => (B::Current, &[]),
            "last" => (B::Last, &[]),
            "asof" => (B::AsOf, &[("cutoff", true)]),
            "map" => (B::Project, &[("transform", true)]),
            "window" => (B::Window, &[("start", false), ("end", false)]),
            _ => return Err(issue(member, E::Unknown)),
        };

        let ordered = order(list, labels)?;

        if ordered.len() != labels.len() {
            return Err(issue(list, E::InvalidCall));
        }

        // Validate an imported row after choosing its vintage, before
        // either exposing it or invoking the first user-provided map.
        let view = if matches!(op, B::Project | B::Last | B::AsOf | B::Current) {
            self.checked_rows(member, view)?
        } else {
            view
        };

        let mut slots = [view; 3];

        for (i, e) in ordered {
            slots[i + 1] = self.value(e, None)?;
        }

        let result = self.apply(list, op, &slots[..op.arity()])?;

        if op == B::Stamp {
            // The VM packs the canonical metadata record in declaration
            // order. Refuse an incompatible standard library replacement.
            let (inst, fields) = self.fields(&self.ty(result).clone(), member)?;

            let instant =
                |ty: &T| matches!(ty,T::Point(p) if &*p.identity=="std.time.Instant" && p.displacement==T::duration());

            let int = T::number(millrace_symbols::Domain::Int);

            if inst.source.child(K::Contract).is_some()
                || inst.source.child(K::Guard).is_some()
                || !matches!(fields.as_slice(),[(a,t,_),(b,u,_),(c,v,_),(d,w,_)]
                    if &**a=="event_time" && instant(t) && &**b=="delivery_time" && instant(u)
                    && &**c=="sequence" && v==&int && &**d=="revision" && w==&int)
            {
                return Err(issue(member, E::TypeMismatch));
            }
        }

        Ok(result)
    }
}
