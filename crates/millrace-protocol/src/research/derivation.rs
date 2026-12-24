use super::{invalid, reference};
use crate::json::{operand, scalar, separator, value_type};
use millrace_expression_evaluator::arithmetic::{normalise, scalar as ratio};
use millrace_numerics::ArithmeticError;
use millrace_symbolic_analysis::{DerivationRule, OpenReason, Relation, ThresholdDerivation};
use millrace_symbols::{BindingSource, InputAccess};
use std::io::{self, Write};

pub(super) fn write_proof(
    out: &mut impl Write,
    proof: &ThresholdDerivation<'_, '_>,
) -> io::Result<()> {
    let q = proof.query();
    let mut background = millrace_core::InlineIndex::default();
    for &(col, val) in proof.background() {
        background.insert(col, val)
    }
    let budget = proof.open_obligations().next().map(|s| s.max_steps);

    let graph = proof.selection().dependencies();
    let expression = graph
        .roots()
        .iter()
        .find(|r| r.0 == q.root)
        .ok_or_else(invalid)?
        .1;
    write!(
        out,
        r#""query":{{"root":"{}","expression":"{}","op":"ge","#,
        q.root.0, expression.0
    )?;
    value_type(out, proof.step_type(0).ok_or_else(invalid)?)?;
    out.write_all(br#""minimum":"#)?;
    scalar(out, ratio(q.minimum))?;
    if let Some(id) = q.parameter {
        write!(out, r#","parameter":"{}""#, id.0)?
    }
    out.write_all(br#"},"bindings":["#)?;
    for (i, input) in proof.selection().resolved_inputs().iter().enumerate() {
        if input.binding.access != InputAccess::Readable {
            return Err(invalid());
        }
        separator(out, i)?;
        write!(out, r#"{{"input":"{}","#, input.id.0)?;
        value_type(out, input.binding.ty)?;
        out.write_all(br#""premise":"#)?;
        if let Some(r) = input.assumption {
            reference(out, r)?
        } else {
            out.write_all(b"null")?
        }
        let value = match input.binding.source {
            BindingSource::Fixed(v) => Some(v),
            BindingSource::Column(col) => {
                write!(out, r#","column":"{}""#, col.0)?;
                background.get(col)
            }
        };
        if let Some(v) = value {
            out.write_all(br#","fixed":"#)?;
            scalar(out, normalise(v, input.binding.ty).map_err(|_| invalid())?)?;
        }
        out.write_all(b"}")?;
    }
    out.write_all(br#"],"derivation":["#)?;
    for (i, s) in proof.steps().iter().enumerate() {
        separator(out, i)?;
        write!(out, r#"{{"index":{i},"operand":"#)?;
        operand(out, s.operand)?;
        let relation = match s.relation {
            Relation::AtLeast => "ge",
            Relation::AtMost => "le",
            Relation::Less => "lt",
            Relation::Greater => "gt",
        };
        write!(out, r#","op":"{relation}","offset":"#)?;
        scalar(out, ratio(s.bound.offset))?;
        out.write_all(br#","coefficient":"#)?;
        scalar(out, ratio(s.bound.coefficient))?;
        match s.rule {
            DerivationRule::Known(v) => write!(out, r#","rule":"known","value":{v}"#)?,
            DerivationRule::Input => out.write_all(br#","rule":"input""#)?,
            DerivationRule::Equivalent(j) => write!(out, r#","rule":"equivalent","next":{j}"#)?,
            DerivationRule::Select {
                guard,
                when_true,
                when_false,
            } => {
                write!(
                    out,
                    r#","rule":"select","yes":{when_true},"no":{when_false},"guard":"#
                )?;
                operand(out, guard)?;
            }
            DerivationRule::Either(a, b) | DerivationRule::Both(a, b) => {
                let rule = if matches!(s.rule, DerivationRule::Either(..)) {
                    "either"
                } else {
                    "both"
                };
                write!(out, r#","rule":"{rule}","children":[{a},{b}]"#)?;
            }
            DerivationRule::Open(reason) => {
                let reason = match reason {
                    OpenReason::StepLimit => "step_limit",
                    OpenReason::UnknownSign => "unknown_sign",
                    OpenReason::NonAffine => "non_affine",
                    OpenReason::SymbolicRounding => "symbolic_rounding",
                    OpenReason::Unsupported => "unsupported",
                    OpenReason::Arithmetic(e) => match e {
                        ArithmeticError::Overflow => "overflow",
                        ArithmeticError::DivisionByZero => "division_by_zero",
                        ArithmeticError::NonPositiveDenominator => "invalid_denominator",
                    },
                };
                let limit = budget.ok_or_else(invalid)?;
                write!(
                    out,
                    r#","rule":"open","reason":"{reason}","max_steps":{limit}"#
                )?;
            }
        }
        out.write_all(b"}")?;
    }
    out.write_all(b"]")
}
