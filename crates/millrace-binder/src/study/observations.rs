//! Static experiment selection. Both cutoffs are absolute Instants. A
//! required projection is a preparation obligation on a typed obs port.
use super::{Checked, Data, E, InputId, K, Map, Node, Number, Scope, T, closed, expr, issue, name};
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
        let ir = closed(self.index, self.module, at, None)?;

        if !matches!(&ir.entries[0].result,T::Point(p) if &*p.identity=="std.time.Instant") {
            return Err(issue(at, E::TypeMismatch));
        }

        let Data::Num(Number::Ratio(q)) = (self.evaluate)(&ir, at.significant_span())? else {
            return Err(issue(at, E::TypeMismatch));
        };

        q.as_integer()
            .and_then(|v| u64::try_from(v).ok())
            .filter(|&v| v <= 1 << 62)
            .ok_or_else(|| issue(at, E::Domain))
    }

    pub(super) fn observation(
        &self,
        n: Node<'a>,
        sources: &Map<Arc<str>, Arc<Source>>,
        id: InputId,
        expected: &T,
    ) -> Checked<Option<Lookup>> {
        if sources.is_empty() || n.kind() != K::Postfix {
            return Ok(None);
        }

        let mut parts = n.parts();

        let Some(source) = parts.next().and_then(|p| sources.get(p.text())) else {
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
            column: column_id,
            decision,
            event,
        }))
    }
}
