//! Derive a guarded order threshold. Optionally demonstrate an open obligation.
#[path = "rebalance/fund.rs"]
mod fund;
#[path = "rebalance/population.rs"]
mod population;
#[path = "rebalance/threshold.rs"]
mod threshold;

use millrace::{
    DerivationRule, DerivationStep, Diagnostic, OperandIr, Rational, Relation, derive_threshold,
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
    let limited = matches!(args.as_slice(), [flag] if flag=="--limited");
    let (wealth, price) = match args.as_slice() {
        [_] if limited => (10_000_000, 2500),
        [] => (10_000_000, 2500),
        [wealth, price] => (wealth.parse()?, price.parse()?),
        _ => return Err("expected --limited or optional wealth and price in öre".into()),
    };
    let model = fund::build_model()?;
    let query = threshold::query();
    let selection = validate_outputs(model.as_ir(), &[query.root])?;
    let background = threshold::background(wealth, price);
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
    if limited {
        let partial = derive_threshold(&selection, query, &background, 2)
            .map_err(|error| format!("invalid query {error:?}"))?;
        for open in partial.open_obligations() {
            println!(
                "{} {:?} at output {}, step {}. {} remains open ({:?}, budget {}). No threshold established.",
                open.code().id(),
                open.outcome(),
                open.root.0,
                open.step,
                predicate(open.predicate),
                open.reason,
                open.max_steps
            );
        }
        run_decision(&selection)?;
        println!("Retrying analysis with a budget of 128 steps.");
    }
    let proof = derive_threshold(&selection, query, &background, 128)
        .map_err(|error| format!("invalid query {error:?}"))?;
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

fn run_decision(selection: &millrace::ValidatedModelSelection<'_>) -> Result<(), Box<dyn Error>> {
    use millrace::{
        BytecodeBackend, Column, PreparedModel, Selection, Target, lower_to_execution_plan,
    };
    let input = population::read(include_str!("../../../docs/fixtures/rebalance.csv"))?;
    let plan = lower_to_execution_plan(selection);
    let prepared = PreparedModel::prepare(
        &plan,
        &BytecodeBackend {
            instruction_limit: 1024,
        },
        Target {
            max_lanes: 1.try_into()?,
        },
    )
    .map_err(|e| format!("preparation failed {e:?}"))?;
    let row = input
        .labels
        .iter()
        .position(|label| *label == "below")
        .ok_or("missing fixture")?;
    let mut run = prepared
        .start(input.instances, input.columns, 1)
        .map_err(|e| format!("binding failed {e:?}"))?;
    run.activate(Selection::Dense {
        start: row,
        count: 1,
    })
    .map_err(|e| format!("activation failed {e:?}"))?;
    let Some(Column::Integer(lots)) = run.latest().unwrap().column(threshold::query().root) else {
        return Err("missing lot count".into());
    };
    println!(
        "Numerical execution succeeded. Fixture row {:?} submitted {} lots.",
        input.labels[row], lots[0]
    );
    Ok(())
}
