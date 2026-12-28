use super::{Action, B, Builder, Checked, E, K, Node, Op, Slot, T, V, args, issue, name};

impl<'a> Builder<'_, 'a> {
    pub(super) fn nullable_member(&mut self, site: Node<'a>, list: Node<'a>, value: Slot) -> Checked<Slot> {
        if list.kind() != K::Arguments || args(list).next().is_some() {
            return Err(issue(site, E::InvalidCall));
        }

        let present = self.emit(site, T::Bool, Op::Present(value));

        match name(site)? {
            "required" => {
                let T::Nullable(inner) = self.ty(value).clone() else {
                    return Err(issue(site, E::TypeMismatch));
                };

                self.push(site, Action::Assert(present, false));

                Ok(self.emit(site, (*inner).clone(), Op::Payload(value)))
            }
            "is_present" => Ok(present),
            "is_absent" => self.apply(site, B::Not, &[present]),
            _ => Err(issue(site, E::Unknown)),
        }
    }

    /// The null branch is control flow. It cannot evaluate a later
    /// operand or skip the postconditions of a nullable function.
    pub(super) fn propagate(&mut self, site: Node<'a>, value: Slot) -> Checked<Slot> {
        let T::Nullable(payload) = self.ty(value).clone() else {
            return Err(issue(site, E::TypeMismatch));
        };

        let present = self.emit(site, T::Bool, Op::Present(value));
        let start = self.f.body.len();

        if let Some(index) = self.yielding.iter().rposition(|t| matches!(t.expected, Some(T::Nullable(_)))) {
            let ty = self.yielding[index].expected.clone().unwrap();
            let absent = self.emit(site, ty, Op::Literal(V::Absent));

            self.push(site, Action::Yield(absent, self.yielding.len() - 1 - index));
        } else if self.allow_return && self.defaults.is_empty() && matches!(self.f.result, T::Nullable(_)) {
            let absent = self.emit(site, self.f.result.clone(), Op::Literal(V::Absent));

            self.return_slot(site, absent)?;
        } else {
            return Err(issue(site, E::Unexpected));
        }

        let no = self.f.body.split_off(start);

        self.push(site, Action::If { test: present, yes: vec![], no });

        Ok(self.emit(site, (*payload).clone(), Op::Payload(value)))
    }
}
