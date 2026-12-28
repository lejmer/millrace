//! Static experiment selection. Both cutoffs are absolute Instants. A
//! required projection is a preparation obligation on a typed obs port.
use super::{Checked, E, InputId, K, Map, Node, Scope, T, expr, issue, name};
use millrace_model_ir::data::{Lookup, Role, Source};
use std::sync::Arc;

impl<'a> Scope<'a, '_> {
    fn cutoff(&self, source: &Source, args: Node<'a>) -> Checked<u64> {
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
        .tick(source, at)
    }

    pub(super) fn observation(
        &self,
        n: Node<'a>,
        sources: &Map<Arc<str>, Arc<Source>>,
        samples: &crate::samples::Samples,
        id: InputId,
        expected: &T,
    ) -> Checked<Option<Lookup>> {
        if sources.is_empty() {
            return Ok(None);
        }

        // A binding supplies a single capability. The selector may reuse
        // or narrow it, but a second source requires a separate binding.
        let mut selected = None;

        for term in n.descendants().filter(|p| p.kind() == K::Postfix) {
            let mut parts = term.parts();

            let Some(head) = parts.next() else {
                continue;
            };

            let (source, partition, label) = if let Some(source) = sources.get(head.text()) {
                (source, None, head.text().to_owned())
            } else if let Some(group) = samples.get(head.text()) {
                let item = parts
                    .next()
                    .filter(|p| p.kind() == K::Member)
                    .ok_or_else(|| issue(term, E::Missing))?;

                let key = name(item)?;
                let partition = group.get(key).ok_or_else(|| issue(item, E::Unknown))?;

                (&partition.source, Some(partition.clone()), format!("{}.{key}", head.text()))
            } else {
                continue;
            };

            if !self.model.observations.contains(&id) {
                return Err(issue(term, E::Inaccessible));
            }

            let member = parts
                .next()
                .filter(|p| p.kind() == K::Member)
                .ok_or_else(|| issue(term, E::Missing))?;

            if name(member)? != "known_at" {
                return Err(issue(member, E::InvalidCall));
            }

            let arguments = parts
                .next()
                .filter(|p| p.kind() == K::Arguments)
                .ok_or_else(|| issue(member, E::Missing))?;

            let decision = self.cutoff(source, arguments)?;

            if let Some((_, _, prior, at, _, _)) = &selected {
                if &label != prior || decision != *at {
                    return Err(issue(term, E::InvalidCall));
                }

                continue;
            }

            // Keep direct projections discoverable in reports. The
            // procedure, including its contracts, is authoritative.
            let (mut event, mut column) = (None, None);

            if term.range() == n.range()
                && let Some(m) = parts.next().filter(|p| p.kind() == K::Member)
                && name(m)? == "asof"
                && let Some(args) = parts.next().filter(|p| p.kind() == K::Arguments)
            {
                event = self.cutoff(source, args).ok();

                if let Some(last) = parts.last().filter(|p| p.kind() == K::Member) {
                    let field = name(last)?;

                    column = source.columns.iter().find_map(|c| match c.role {
                        Role::Value(id) if &*c.name == field => Some(id),
                        _ => None,
                    });
                }
            }

            selected = Some((source.clone(), partition, label, decision, event, column));
        }

        let Some((source, partition, label, decision, event, column)) = selected else {
            return Ok(None);
        };

        let selector = crate::routine::expression_with_view(
            self.index,
            self.module,
            n,
            Some(expected),
            Some((&label, T::View(source.view_schema()))),
        )?;

        Ok(Some(Lookup {
            source,
            partition,
            decision,
            event,
            column,
            selector,
        }))
    }
}
