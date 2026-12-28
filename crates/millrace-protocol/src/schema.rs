//! Shared wire representation of semantic types.
use millrace_symbols::{Axis, CoordinateSpace, Domain, Type, UnitPower};
use serde_json::{Value, json};

fn axis(a: &Axis) -> Value {
    match a {
        Axis::Space(space) => match &**space {
            CoordinateSpace::Extent(name, size) => json!({"space":name,"size":size}),
            CoordinateSpace::Labelled(name, labels) => {
                json!({"space":name,"labels":labels.iter().map(|b| &*b.identity).collect::<Vec<_>>()})
            }
        },
        _ => json!(a.size()),
    }
}

fn exponent(p: UnitPower) -> Value {
    match p.as_integer() {
        Some(n) => json!(n),
        None => json!({"numerator":p.numerator(), "denominator":p.denominator()}),
    }
}

pub fn ty(t: &Type) -> Value {
    match t {
        Type::Enum(e) => json!({"domain":"enum","name":&*e.identity,"members":e.variants.keys().collect::<Vec<_>>()}),
        Type::Schema(s) | Type::View(s) => json!({
            "domain":if matches!(t, Type::View(_)) {"view"} else {"dataset"},
            "name": s.identity.as_deref(),
            "arguments": s.arguments.iter().map(ty).collect::<Vec<_>>(),
            "payload":ty(&s.payload)
        }),
        Type::Nullable(t) => json!({"domain":"nullable","inner":ty(t)}),
        Type::Bool => json!({"domain":"bool"}),
        Type::Number(domain, measure) => {
            let domain = match domain {
                Domain::Int => "int",
                Domain::Real => "real",
                Domain::Complex => "complex",
                Domain::Rational => "rational",
                Domain::ExactComplex => "exact_complex",
            };

            let basis: Vec<_> = measure
                .0
                .iter()
                .map(|(b, p)| {
                    json!({
                        "unit":&*b.identity,"dimension":&*b.dimension,"power":exponent(*p),"scale":b.scale
                    })
                })
                .collect();

            json!({"domain":domain,"basis":basis,"scale":measure.scale_power().map(exponent)})
        }
        Type::Vector(t, n, row) => json!({"domain":"vector","element":ty(t),"axis":axis(n),"row":row}),
        Type::Matrix(t, m, n) => json!({"domain":"matrix","element":ty(t),"rows":axis(m),"columns":axis(n)}),
        Type::Sequence(t) => json!({"domain":"sequence","element":ty(t)}),
        Type::Point(p) => {
            json!({"domain":"point","name":&*p.identity,"arguments":p.arguments.iter().map(ty).collect::<Vec<_>>(),"displacement":ty(&p.displacement)})
        }
        Type::Nominal(id, args) => {
            json!({"domain":"nominal","name":&**id,"arguments":args.iter().map(ty).collect::<Vec<_>>()})
        }
        Type::Pattern(fields) => json!({"domain":"pattern","fields":fields.iter().map(ty).collect::<Vec<_>>()}),
        Type::Tuple(fields) => json!({"domain":"tuple","fields":fields.iter().map(ty).collect::<Vec<_>>()}),
        Type::Model(inputs, result) | Type::Callable(inputs, result) => {
            let inputs: Vec<_> = inputs
                .iter()
                .map(|(name, t, pos)| {
                    json!({
                        "name": &**name, "type": ty(t), "positional": pos
                    })
                })
                .collect();

            json!({"domain":if matches!(t,Type::Model(..)){"model"}else{"callable"}, "inputs": inputs, "result": ty(result)})
        }
        Type::UnitExpression(u) => {
            json!({"domain":"unit_expression","factors":u.0.iter().map(|(basis,power)|json!({"name":&*basis.identity,"power":exponent(*power)})).collect::<Vec<_>>()})
        }
        Type::Unit(b) => json!({"domain":"unit","name":&*b.identity,"dimension":&*b.dimension,"scale":b.scale}),
        Type::Axis(a) => json!({"domain":"axis","axis":axis(a)}),
    }
}
