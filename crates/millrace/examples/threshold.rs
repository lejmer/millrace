//! Derive a guarded order threshold without compiling or executing a kernel.
#[path = "rebalance/fund.rs"]
mod fund;
#[path = "rebalance/threshold.rs"]
mod threshold;

use millrace::{
    DerivationRule, DerivationStep, OperandIr, Rational, Relation, derive_threshold,
    validate_outputs,
};
use std::error::Error;

fn amount(n: Rational) -> String {
    if n.denominator() == 1 {
        return n.numerator().to_string();
    }
    format!("{}/{}", n.numerator(), n.denominator())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (wealth, price) = match args.as_slice() {
        [] => (10_000_000, 2500),
        [wealth, price] => (wealth.parse()?, price.parse()?),
        _ => return Err("expected optional wealth and price in öre".into()),
    };
    let model = fund::build_model()?;
    let query = threshold::query();
    let selection = validate_outputs(model.as_ir(), &[query.root])?;
    let background = threshold::background(wealth, price);
    let proof = derive_threshold(&selection, query, &background, 128)
        .map_err(|error| format!("invalid query {error:?}"))?;
    let name = |op| match op {
        OperandIr::Expression(id) => format!("expression {}", id.0),
        OperandIr::Input(id) => {
            let slot = selection.dependencies().input_index(id).unwrap();
            let reference = selection.resolved_inputs()[slot].assumption.unwrap();
            model
                .as_ir()
                .assumptions
                .get(reference.id)
                .unwrap()
                .name
                .to_string()
        }
    };
    let predicate = |s: &DerivationStep| {
        let cmp = match s.relation {
            Relation::AtLeast => ">=",
            Relation::AtMost => "<=",
            Relation::Greater => ">",
            Relation::Less => "<",
        };
        let b = s.bound;
        let mut rhs = amount(b.offset);
        if b.coefficient.numerator() != 0 {
            let parameter = name(OperandIr::Input(query.parameter.unwrap()));
            let factor = if b.coefficient.numerator() == 1 {
                format!("{parameter} / {}", b.coefficient.denominator())
            } else {
                format!("{parameter} * {}", amount(b.coefficient))
            };
            if b.offset.numerator() == 0 {
                rhs = factor;
            } else {
                rhs.push_str(&format!(" + {factor}"));
            }
        }
        format!("{} {cmp} {rhs}", name(s.operand))
    };
    println!(
        "On successful evaluation, output {} >= {} lot",
        query.root.0,
        amount(query.minimum)
    );
    if let DerivationRule::Select {
        guard,
        when_true,
        when_false,
    } = proof.steps()[0].rule
    {
        let condition = |i| {
            let s = proof.conclusion(i).unwrap();
            match s.rule {
                DerivationRule::Known(value) => value.to_string(),
                DerivationRule::Input => predicate(s),
                _ => format!("see step {i}"),
            }
        };
        println!(
            "If {} then {} else {}",
            name(guard),
            condition(when_true),
            condition(when_false)
        );
    }
    for (i, s) in proof.steps().iter().enumerate() {
        let rule = match s.rule {
            DerivationRule::Select {
                guard,
                when_true,
                when_false,
            } => format!(
                "if {} then step {when_true} else step {when_false}",
                name(guard)
            ),
            DerivationRule::Equivalent(next) => format!("step {next}"),
            DerivationRule::Known(truth) => truth.to_string(),
            DerivationRule::Input => "required input condition".into(),
            other => format!("{other:?}"),
        };
        println!("{i:2}  {}    {rule}", predicate(s));
    }
    if !proof.is_complete() {
        println!("Open obligations remain");
    }
    Ok(())
}
