//! Contextual timestamp literals. The library owns calendar validity
//! and the time scale. The compiler only unpacks the lexical components.
use super::{Builder, Checked, D, E, K, N, Node, Op, Slot, T, V, issue};
use millrace_numerics::Rational;

fn digits(s: &str) -> Option<i64> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }

    s.parse().ok()
}

fn parse(s: &str) -> Option<[V; 7]> {
    let zulu = s.ends_with('Z');
    let t = s.strip_suffix('Z').unwrap_or(s);

    if !t.is_ascii()
        || t.len() < 19
        || !t[4..].starts_with('-')
        || !t[7..].starts_with('-')
        || !t[10..].starts_with('T')
        || !t[13..].starts_with(':')
        || !t[16..].starts_with(':')
    {
        return None;
    }

    let mut second = Rational::from(digits(&t[17..19])?);

    if t.len() > 19 {
        let fraction = t[19..].strip_prefix('.')?;

        if fraction.len() > 9 {
            return None;
        }

        let part = Rational::new(digits(fraction)?, 10i64.pow(fraction.len() as u32)).ok()?;

        second = second.checked_add(part).ok()?;
    }

    let number = |x: &str| digits(x).map(|v| V::Num(N::Int(v)));

    Some([
        number(&t[..4])?,
        number(&t[5..7])?,
        number(&t[8..10])?,
        number(&t[11..13])?,
        number(&t[14..16])?,
        V::Num(N::Ratio(second)),
        V::Bool(zulu),
    ])
}

impl<'a> Builder<'_, 'a> {
    pub(super) fn timestamp(&mut self, site: Node<'a>, ty: &T, text: &str) -> Checked<Slot> {
        let values = parse(text).ok_or_else(|| issue(site, E::Domain))?;

        let (inst, fields) = self.fields(ty, site)?;

        let names = ["year", "month", "day", "hour", "minute", "second", "zulu"];
        let invalid = || issue(site, E::TypeMismatch);

        if fields.len() != names.len() || inst.source.kind() != K::Nominal {
            return Err(invalid());
        }

        let mut slots = Vec::with_capacity(names.len());

        for (((label, t, _), name), v) in fields.iter().zip(names).zip(values) {
            let expected = match v {
                V::Num(N::Int(_)) => T::number(D::Int),
                V::Num(N::Ratio(_)) => T::number(D::Rational),
                V::Bool(_) => T::Bool,
                _ => unreachable!(),
            };

            if &**label != name || *t != expected {
                return Err(invalid());
            }

            slots.push(self.emit(site, t.clone(), Op::Literal(v)));
        }

        self.check_fields(inst, &fields, &slots)?;

        Ok(self.emit(site, ty.clone(), Op::Record(slots.into())))
    }
}
