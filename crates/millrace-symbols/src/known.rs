//! Canonical declarations used by language operations. Match resolved
//! nominal identities and substitutions, including after alias expansion.
use crate::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Scalar,
    Aggregate,
    Capability,
    Dimension,
    Unit,
    Quantity,
    Point,
    Nominal,
    Enum,
    Dataset,
    Opaque,
}

pub struct Declaration {
    pub module: Option<&'static str>,
    pub name: &'static str,
    pub shape: Shape,
    pub signature: &'static str,
}

pub struct Method {
    pub operation: Operation,
    pub parameters: &'static [(&'static str, bool)],
}

include!(concat!(env!("OUT_DIR"), "/catalog.rs"));

pub fn instant(ty: &Type) -> bool {
    matches!(ty,Type::Point(p) if p.identity.as_ref()==names::INSTANT && p.displacement==Type::duration())
}

pub fn iteration(t: &Type) -> Option<(&Type, &Type)> {
    let Type::Nominal(name, args) = t else {
        return None;
    };

    let [state, item] = args.as_ref() else {
        return None;
    };

    (name.as_ref() == names::ITERATOR).then_some((state, item))
}

pub fn step(t: &Type, state: &Type, item: &Type) -> bool {
    matches!(t, Type::Nominal(name, args)
        if name.as_ref() == names::STEP
        && matches!(args.as_ref(), [s, i] if s == state && i == item))
}

pub struct Collection<'a> {
    pub name: &'static str,
    pub key: &'a Type,
    pub value: Option<&'a Type>,
}

pub fn collection(ty: &Type) -> Option<Collection<'_>> {
    let Type::Nominal(id, args) = ty else {
        return None;
    };

    match (id.as_ref(), args.as_ref()) {
        (names::MAP, [key, value]) => Some(Collection { name: names::MAP, key, value: Some(value) }),
        (names::SET, [key]) => Some(Collection { name: names::SET, key, value: None }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_methods_are_not_available_through_unrelated_modules() {
        for name in ["next_row", "stamp", "current"] {
            assert!(method(names::VIEW, name, "std.observations").is_some());
            assert!(method(names::VIEW, name, "std.observations.private").is_none());
            assert!(method("quotes.view", name, "std.observations").is_none());
        }
    }

    #[test]
    fn source_methods_use_the_declared_calling_convention() {
        let w = method(names::VIEW, "window", "example").unwrap();

        assert_eq!(w.parameters, &[("start", false), ("end", false)]);
        assert_eq!(method(names::VIEW, "asof", "example").unwrap().parameters, &[("cutoff", true)]);
        assert!(method(names::REAL, "window", "example").is_none());
    }
}
