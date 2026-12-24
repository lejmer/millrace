//! V1 uses only fixed schema tokens and numbers. Model text is resolved
//! through stable references, never interpolated into the JSON.
use std::io::{self, Write};

use millrace_expression_ir::{BinaryOperator, OperandIr};
use millrace_symbols::{Currency, NumberDomain, ScalarValue, Unit, ValueType};

use crate::{Decision, RESULT_VERSION, RealisedOperation};

impl Decision {
    /// Stream one decision without building a second, formatted tree.
    pub fn write_json(&self, mut out: impl Write) -> io::Result<()> {
        if self.version != RESULT_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "unsupported result version",
            ));
        }
        write!(
            out,
            r#"{{"version":{},"sequence":"{}","position":"{}","instance":"{}","outputs":["#,
            self.version, self.sequence, self.position, self.instance.0
        )?;
        for (i, output) in self.outputs.iter().enumerate() {
            separator(&mut out, i)?;
            write!(
                out,
                r#"{{"root":"{}","expression":"{}","#,
                output.root.0, output.expression.0
            )?;
            quantity(&mut out, output.ty, output.value)?;
            out.write_all(b"}")?;
        }
        out.write_all(br#"],"inputs":["#)?;
        for (i, input) in self.inputs.iter().enumerate() {
            separator(&mut out, i)?;
            write!(out, r#"{{"input":"{}","#, input.input.0)?;
            if let Some(column) = input.column {
                write!(out, r#""column":"{}","#, column.0)?;
            }
            if let Some(a) = input.assumption {
                write!(
                    out,
                    r#""assumption":{{"id":"{}","revision":{}}},"#,
                    a.id.0, a.revision
                )?;
            }
            quantity(&mut out, input.ty, input.value)?;
            out.write_all(b"}")?;
        }
        out.write_all(br#"],"steps":["#)?;
        for (i, step) in self.steps.iter().enumerate() {
            separator(&mut out, i)?;
            write!(out, r#"{{"expression":"{}","#, step.expression.0)?;
            operation(&mut out, step.operation)?;
            quantity(&mut out, step.ty, step.value)?;
            out.write_all(b"}")?;
        }
        out.write_all(b"]}")
    }
}

pub(super) fn separator(out: &mut impl Write, i: usize) -> io::Result<()> {
    if i != 0 {
        out.write_all(b",")?;
    }
    Ok(())
}

pub(super) fn operand(out: &mut impl Write, v: OperandIr) -> io::Result<()> {
    match v {
        OperandIr::Expression(id) => write!(out, r#"{{"expression":"{}"}}"#, id.0),
        OperandIr::Input(id) => write!(out, r#"{{"input":"{}"}}"#, id.0),
    }
}

fn operation(out: &mut impl Write, operation: RealisedOperation) -> io::Result<()> {
    match operation {
        RealisedOperation::Zero => out.write_all(br#""op":"zero","#),
        RealisedOperation::One => out.write_all(br#""op":"one","#),
        RealisedOperation::Binary { op, left, right } => {
            let name = match op {
                BinaryOperator::Add => "add",
                BinaryOperator::Subtract => "subtract",
                BinaryOperator::Multiply => "multiply",
                BinaryOperator::Divide => "divide",
                BinaryOperator::Max => "max",
                BinaryOperator::Greater => "greater",
            };
            write!(out, r#""op":"{name}","left":"#)?;
            operand(out, left)?;
            out.write_all(br#","right":"#)?;
            operand(out, right)?;
            out.write_all(b",")
        }
        RealisedOperation::Floor(value) => {
            out.write_all(br#""op":"floor","operand":"#)?;
            operand(out, value)?;
            out.write_all(b",")
        }
        RealisedOperation::Branch {
            guard,
            taken,
            selected,
        } => {
            write!(out, r#""op":"branch","taken":{taken},"guard":"#)?;
            operand(out, guard)?;
            out.write_all(br#","selected":"#)?;
            operand(out, selected)?;
            out.write_all(b",")
        }
    }
}

pub(super) fn quantity(out: &mut impl Write, ty: ValueType, value: ScalarValue) -> io::Result<()> {
    value_type(out, ty)?;
    out.write_all(br#""value":"#)?;
    scalar(out, value)
}

pub(super) fn value_type(out: &mut impl Write, ty: ValueType) -> io::Result<()> {
    match ty {
        ValueType::Boolean => out.write_all(br#""domain":"boolean","#)?,
        ValueType::Quantity(q) => {
            let domain = match q.domain {
                NumberDomain::Integer => "integer",
                NumberDomain::Rational => "rational",
            };
            let (unit, currency, instrument) = match q.unit {
                Unit::Scalar => ("scalar", None, None),
                Unit::Money(c) => ("money", Some(c), None),
                Unit::Price(c, id) => ("price", Some(c), Some(id)),
                Unit::SharesPerLot(id) => ("shares_per_lot", None, Some(id)),
                Unit::CostPerLot(c, id) => ("cost_per_lot", Some(c), Some(id)),
                Unit::Lots(id) => ("lots", None, Some(id)),
                Unit::Shares(id) => ("shares", None, Some(id)),
            };
            write!(out, r#""domain":"{domain}","unit":"{unit}","#)?;
            if let Some(c) = currency {
                let code = match c {
                    Currency::SEK => "SEK",
                    Currency::EUR => "EUR",
                };
                write!(out, r#""currency":"{code}","#)?;
            }
            if let Some(id) = instrument {
                write!(out, r#""instrument":"{}","#, id.0)?;
            }
        }
    }
    Ok(())
}

pub(super) fn scalar(out: &mut impl Write, value: ScalarValue) -> io::Result<()> {
    match value {
        ScalarValue::Boolean(v) => write!(out, "{v}"),
        ScalarValue::Integer(v) => write!(out, r#""{v}""#),
        ScalarValue::Ratio {
            numerator,
            denominator,
        } => write!(
            out,
            r#"{{"numerator":"{numerator}","denominator":"{denominator}"}}"#
        ),
    }
}
