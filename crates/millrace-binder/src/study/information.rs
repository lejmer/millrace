//! Information contracts use declaration identities. No source payload is
//! needed to resolve an allowlist or a knowledge boundary.
use super::{Checked, E, K, Node, Read, Scope, Token, expr, issue, marker, path};
use crate::samples::{Context, Samples, Sources};
use millrace_model_ir::information::{Information, Origin, Restriction};

impl<'a> Scope<'a, '_> {
    fn origin(&self, n: Node<'a>, sources: &Sources, samples: &Samples) -> Checked<Origin> {
        let key = path(n);

        if let Some(data) = sources.get(key.as_str()) {
            return Ok(Origin::Source(data.site));
        }

        if let Some((group, part)) = key.split_once('.')
            && let Some(partition) = samples.get(group).and_then(|v| v.get(part))
        {
            return Ok(Origin::Partition(partition.site));
        }

        if let Read::Port(id) = self.read(&key, n)?.0 {
            return Ok(Origin::Port(id));
        }

        Err(issue(n, E::TypeMismatch))
    }

    pub(super) fn information(
        &self,
        condition: Node<'a>,
        clause: Node<'a>,
        guard: Option<usize>,
        sources: &Sources,
        samples: &Samples,
    ) -> Checked<Option<Information>> {
        let negated = condition.kind() == K::Unary && marker(condition, Token::Not);

        let call = if negated {
            expr(condition)?
        } else {
            condition
        };

        if call.kind() != K::Postfix {
            return Ok(None);
        }

        let mut parts = call.parts();

        let Some(head) = parts.next() else {
            return Ok(None);
        };

        let key = head.text();

        if !matches!(key, "depends_on" | "depends_only_on" | "available_at" | "known_by")
            || self.index.resolve(self.module, key).is_some()
        {
            return Ok(None);
        }

        let list = parts
            .next()
            .filter(|a| a.kind() == K::Arguments && parts.next().is_none())
            .ok_or_else(|| issue(call, E::InvalidCall))?;

        let args = list
            .parts()
            .filter(|p| p.kind() == K::Argument)
            .map(|p| {
                if p.name().is_some() {
                    return Err(issue(p, E::InvalidCall));
                }

                expr(p)
            })
            .collect::<Checked<Vec<_>>>()?;

        let (first, rest) = args.split_first().ok_or_else(|| issue(call, E::InvalidCall))?;

        let (term, _) = self.term(*first, None)?;

        let post = marker(clause, Token::Ensures);

        if matches!(term.read, Read::Output(_)) && !post {
            return Err(issue(*first, E::Inaccessible));
        }

        let ctx = Context {
            index: self.index,
            module: self.module,
            evaluate: self.evaluate,
        };

        let restriction = match (key, rest) {
            ("depends_on", [other]) => Restriction::Depends(self.origin(*other, sources, samples)?),
            ("depends_only_on", [_, ..]) => {
                Restriction::Only(rest.iter().map(|&n| self.origin(n, sources, samples)).collect::<Checked<_>>()?)
            }
            ("available_at", [at]) => Restriction::Available(ctx.instant(*at)?),
            ("known_by", [observer, at]) => {
                if path(*observer) != self.instance {
                    return Err(issue(*observer, E::Inaccessible));
                }

                Restriction::Available(ctx.instant(*at)?)
            }
            _ => return Err(issue(call, E::InvalidCall)),
        };

        Ok(Some(Information {
            term,
            restriction,
            guard,
            post,
            negated,
            mandatory: marker(clause, Token::Static),
            site: condition.significant_span(),
        }))
    }
}
