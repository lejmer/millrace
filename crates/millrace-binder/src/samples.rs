//! Bind static sample windows before resolving their consumers. All
//! restrictions are checked against logical schemas, never filenames.
use crate::{
    Index,
    index::issue,
    routine::{closed, expr, is_expr, marker, name},
    scalar::Evaluate,
};
use millrace_diagnostics::{Issue, IssueKind as E};
use millrace_expression_ir::routine::Data;
use millrace_model_ir::data::{Partition, Purpose, Source};
use millrace_numerics::Number;
use millrace_symbols::Type;
use millrace_syntax::{Kind as K, SyntaxNode as Node, TokenKind as Token};
use std::collections::BTreeMap as Map;
use std::sync::Arc;

type Checked<T> = Result<T, Issue>;
type Group = Map<Arc<str>, Arc<Partition>>;

pub(crate) use millrace_model_ir::data::Samples;

pub(crate) type Sources = Map<Arc<str>, Arc<Source>>;

pub(crate) struct Context<'a> {
    pub index: &'a Index,
    pub module: &'a str,
    pub evaluate: Evaluate,
}

impl Context<'_> {
    fn constant(&self, n: Node<'_>) -> Checked<Data> {
        let ir = closed(self.index, self.module, n, None)?;

        (self.evaluate)(&ir, n.significant_span())
    }

    pub(crate) fn instant(&self, at: Node<'_>) -> Checked<millrace_numerics::Rational> {
        let ir = closed(self.index, self.module, at, None)?;

        if !matches!(&ir.entries[0].result,Type::Point(p) if &*p.identity=="std.time.Instant") {
            return Err(issue(at, E::TypeMismatch));
        }

        let Data::Num(Number::Ratio(q)) = (self.evaluate)(&ir, at.significant_span())? else {
            return Err(issue(at, E::TypeMismatch));
        };

        if q.numerator() < 0 {
            return Err(issue(at, E::Domain));
        }

        Ok(q)
    }

    pub(crate) fn tick(&self, source: &Source, at: Node<'_>) -> Checked<u64> {
        source
            .frequency
            .grid()
            .ticks(self.instant(at)?)
            .ok_or_else(|| issue(at, E::Domain).with_related(source.site))
    }

    fn partition(&self, n: Node<'_>, sources: &Sources, sample: Arc<str>) -> Checked<Partition> {
        let role = n
            .parts()
            .filter(|p| p.kind() == K::Identifier)
            .nth(1)
            .ok_or_else(|| issue(n, E::Missing))?;

        let purpose = match role.text() {
            "training" => Purpose::Training,
            "validation" => Purpose::Validation,
            "holdout" => Purpose::Holdout,
            _ => return Err(issue(role, E::Unknown)),
        };

        let selection = expr(n)?;
        let mut parts = selection.parts();

        let base = parts
            .next()
            .filter(|p| p.kind() == K::Identifier)
            .ok_or_else(|| issue(selection, E::TypeMismatch))?;

        let source = sources.get(base.text()).ok_or_else(|| issue(base, E::Unknown))?;

        let method = parts
            .next()
            .filter(|p| p.kind() == K::Member)
            .ok_or_else(|| issue(selection, E::Missing))?;

        if name(method)? != "window" {
            return Err(issue(method, E::InvalidCall));
        }

        let args = parts
            .next()
            .filter(|p| p.kind() == K::Arguments && parts.next().is_none())
            .ok_or_else(|| issue(selection, E::InvalidCall))?;

        let mut start = None;
        let mut end = None;

        for arg in args.parts().filter(|p| p.kind() == K::Argument) {
            let slot = match name(arg)? {
                "start" => &mut start,
                "end" => &mut end,
                _ => return Err(issue(arg, E::InvalidCall)),
            };

            if slot.replace(self.tick(source, expr(arg)?)?).is_some() {
                return Err(issue(arg, E::Duplicate));
            }
        }

        let (Some(start), Some(end)) = (start, end) else {
            return Err(issue(args, E::Missing));
        };

        if start >= end {
            return Err(issue(args, E::Domain));
        }

        Ok(Partition {
            sample,
            name: name(n)?.into(),
            source: source.clone(),
            purpose,
            start,
            end,
            site: n.significant_span(),
        })
    }

    fn clause(&self, clause: Node<'_>, group: &Group, enabled: bool) -> Checked<()> {
        for condition in clause.parts().filter(|p| is_expr(*p)) {
            if condition.kind() == K::Postfix && condition.parts().next().is_some_and(|p| p.text() == "disjoint") {
                if !marker(clause, Token::Ensures) {
                    return Err(issue(condition, E::Inaccessible));
                }

                let mut parts = condition.parts().skip(1);

                let args = parts
                    .next()
                    .filter(|p| p.kind() == K::Arguments && parts.next().is_none())
                    .ok_or_else(|| issue(condition, E::InvalidCall))?;

                let mut args = args.parts().filter(|p| p.kind() == K::Argument);

                let mut member = || {
                    let arg = args
                        .next()
                        .filter(|a| a.name().is_none())
                        .ok_or_else(|| issue(condition, E::InvalidCall))?;

                    let value = expr(arg)?;

                    group.get(value.trimmed()).ok_or_else(|| issue(value, E::Unknown))
                };

                let a = member()?;
                let b = member()?;

                if args.next().is_some() {
                    return Err(issue(condition, E::InvalidCall));
                }

                if enabled && a.overlaps(b) {
                    return Err(issue(condition, E::Contract).with_related(a.site).with_related(b.site));
                }
            } else {
                let ir = closed(self.index, self.module, condition, None)?;

                if ir.entries[0].result != Type::Bool {
                    return Err(issue(condition, E::TypeMismatch));
                }

                if enabled && !matches!((self.evaluate)(&ir, condition.significant_span())?, Data::Bool(true)) {
                    return Err(issue(condition, E::Contract));
                }
            }
        }

        Ok(())
    }

    pub(crate) fn bind(&self, n: Node<'_>, sources: &Sources, samples: &mut Samples) -> Checked<()> {
        let sample: Arc<str> = name(n)?.into();

        if samples.contains_key(&sample) || sources.contains_key(&sample) {
            return Err(issue(n, E::Duplicate));
        }

        let mut group = Group::new();

        for item in n.parts().filter(|p| p.kind() == K::Partition) {
            let partition = self.partition(item, sources, sample.clone())?;

            if group.insert(partition.name.clone(), Arc::new(partition)).is_some() {
                return Err(issue(item, E::Duplicate));
            }
        }

        if group.is_empty() {
            return Err(issue(n, E::Missing));
        }

        // Sweep by logical schema and starting instant. Track the furthest
        // endpoint in each role, avoiding quadratic pairwise intersections.
        let mut ordered: Vec<_> = group.values().map(Arc::as_ref).collect();

        ordered.sort_unstable_by_key(|p| p.interval().unwrap().start);

        let mut furthest = Map::new();

        for p in ordered {
            let key = (&p.source.schema, &p.source.arguments);
            let by_role = furthest.entry(key).or_insert_with(Map::<Purpose, &Partition>::new);

            for other in by_role.values() {
                if p.purpose != other.purpose && p.overlaps(other) {
                    return Err(Issue::new(p.site, E::Contract).with_related(other.site));
                }
            }

            if by_role
                .get(&p.purpose)
                .is_none_or(|old| old.interval().unwrap().end < p.interval().unwrap().end)
            {
                by_role.insert(p.purpose, p);
            }
        }

        for item in n.parts() {
            match item.kind() {
                K::Guard => {
                    let Data::Bool(enabled) = self.constant(expr(item)?)? else {
                        return Err(issue(item, E::TypeMismatch));
                    };

                    for clause in item.parts().filter(|p| p.kind() == K::Contract) {
                        self.clause(clause, &group, enabled)?;
                    }
                }
                K::Contract => self.clause(item, &group, true)?,
                _ => {}
            }
        }

        samples.insert(sample, group);

        Ok(())
    }
}
