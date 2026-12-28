use super::call::order;
use super::{B, Builder, Checked, E, Node, Slot, issue, name};

impl<'a> Builder<'_, 'a> {
    pub(super) fn view_method(&mut self, member: Node<'a>, list: Node<'a>, view: Slot) -> Checked<Slot> {
        let (op, labels): (B, &[(&str, bool)]) = match name(member)? {
            "known_at" => (B::KnownAt, &[("cutoff", true)]),
            "window" => (B::Window, &[("start", false), ("end", false)]),
            _ => return Err(issue(member, E::Unknown)),
        };

        let ordered = order(list, labels)?;

        if ordered.len() != labels.len() {
            return Err(issue(list, E::InvalidCall));
        }

        let mut slots = [view; 3];

        for (i, e) in ordered {
            slots[i + 1] = self.value(e, None)?;
        }

        self.apply(list, op, &slots[..op.arity()])
    }
}
