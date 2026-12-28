//! Static experiment selection. Both cutoffs are absolute Instants. A
//! required projection is a preparation obligation on a typed obs port.
use super::{Checked, E, InputId, K, Map, Node, Scope, T, expr, issue, name};
use millrace_model_ir::data::{Lookup, Role, Source};
use std::sync::Arc;

impl<'a> Scope<'a, '_> {
    fn cutoff(&self, args: Node<'a>) -> Checked<u64> {
        let mut arguments = args.parts().filter(|n| n.kind() == K::Argument);

        let a = arguments
            .next()
            .filter(|n| n.name().is_none())
            .ok_or_else(|| issue(args, E::InvalidCall))?;

        if arguments.next().is_some() {
            return Err(issue(args, E::InvalidCall));
        }

        let at = expr(a)?;

        crate::samples::Context {
            index: self.index,
            module: self.module,
            evaluate: self.evaluate,
        }
        .instant(at)
    }

    pub(super) fn observation(
        &self,
        n: Node<'a>,
        sources: &Map<Arc<str>, Arc<Source>>,
        samples: &crate::samples::Samples,
        id: InputId,
        expected: &T,
    ) -> Checked<Option<Lookup>> {
        if sources.is_empty() || n.kind() != K::Postfix {
            return Ok(None);
        }

        let mut parts = n.parts();

        let Some(head) = parts.next() else {
            return Ok(None);
        };

        let (source, partition) = if let Some(source) = sources.get(head.text()) {
            (source, None)
        } else if let Some(group) = samples.get(head.text()) {
            let item = parts
                .next()
                .filter(|p| p.kind() == K::Member)
                .ok_or_else(|| issue(n, E::Missing))?;

            let partition = group.get(name(item)?).ok_or_else(|| issue(item, E::Unknown))?;

            (&partition.source, Some(partition.clone()))
        } else {
            return Ok(None);
        };

        if !self.model.observations.contains(&id) {
            return Err(issue(n, E::Inaccessible));
        }

        let mut method = |key: &str| {
            let member = parts
                .next()
                .filter(|p| p.kind() == K::Member)
                .ok_or_else(|| issue(n, E::InvalidCall))?;

            if name(member)? != key {
                return Err(issue(member, E::InvalidCall));
            }

            parts
                .next()
                .filter(|p| p.kind() == K::Arguments)
                .ok_or_else(|| issue(member, E::InvalidCall))
        };

        let decision = self.cutoff(method("known_at")?)?;
        let event = self.cutoff(method("asof")?)?;
        let required = method("required")?;

        if required.child(K::Argument).is_some() {
            return Err(issue(required, E::InvalidCall));
        }

        let member = parts
            .next()
            .filter(|p| p.kind() == K::Member && parts.next().is_none())
            .ok_or_else(|| issue(n, E::InvalidCall))?;

        let field = name(member)?;

        let column = source
            .columns
            .iter()
            .find(|c| &*c.name == field)
            .ok_or_else(|| issue(member, E::Unknown))?;

        let Role::Value(column_id) = column.role else {
            return Err(issue(member, E::Inaccessible));
        };

        if &column.ty != expected {
            return Err(issue(member, E::TypeMismatch).with_related(column.site));
        }

        Ok(Some(Lookup {
            source: source.clone(),
            partition,
            column: column_id,
            decision,
            event,
        }))
    }
}
