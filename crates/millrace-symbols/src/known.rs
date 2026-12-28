//! Canonical declarations used by language operations. Match resolved
//! nominal identities and substitutions, including after alias expansion.
use crate::Type;

pub fn iteration(t: &Type) -> Option<(&Type, &Type)> {
    let Type::Nominal(name, args) = t else {
        return None;
    };

    let [state, item] = args.as_ref() else {
        return None;
    };

    (name.as_ref() == "std.iteration.Iterator").then_some((state, item))
}

pub fn step(t: &Type, state: &Type, item: &Type) -> bool {
    matches!(t, Type::Nominal(name, args)
        if name.as_ref() == "std.iteration.Step"
        && matches!(args.as_ref(), [s, i] if s == state && i == item))
}
