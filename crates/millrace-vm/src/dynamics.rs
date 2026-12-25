//! VM adapter for the backend contract. It receives no scheduler or ledger handles.
use crate::procedure::{Cause, Limits, Machine};
use millrace_backend::dynamics::Kernels;
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::{dynamics::RoutineKernelPlan, procedure::ProcedurePlan};
use millrace_expression_ir::routine::Data;
use millrace_numerics::Number;
use millrace_symbols::dynamics::{Kind, Value};

pub fn internal(v: Value) -> Data {
    match v {
        Value::Ratio { numerator, denominator } => Data::Num(Number::Ratio(
            millrace_numerics::Rational::new(numerator, denominator).expect("validated ratio"),
        )),
        Value::Shares { units, .. } | Value::LotSize { units, .. } => Data::Num(Number::Int(units)),
        Value::Price { minor, .. } => Data::Num(Number::Ratio(minor.into())),
        Value::Bool(v) => Data::Bool(v),
        Value::Int(v) => Data::Num(Number::Int(v)),
        Value::Real(v) => Data::Num(Number::Real(v)),
        Value::Money { minor, .. } => Data::Num(Number::Ratio(minor.into())),
        Value::Account(i) => Data::Num(Number::Int(i.into())),
    }
}

pub fn external(v: &Data, k: Kind) -> Result<Value, Fault> {
    Ok(match (k, v) {
        (Kind::Ratio, Data::Num(Number::Ratio(x))) => Value::Ratio {
            numerator: x.numerator(),
            denominator: x.denominator(),
        },
        (Kind::Shares(asset), Data::Num(Number::Int(units))) => Value::Shares { asset, units: *units },
        (Kind::LotSize(asset), Data::Num(Number::Int(units))) if *units > 0 => Value::LotSize { asset, units: *units },
        (Kind::Price { asset, unit }, Data::Num(Number::Ratio(x))) if x.denominator() == 1 && x.numerator() > 0 => {
            Value::Price { asset, unit, minor: x.numerator() }
        }
        (Kind::Bool, Data::Bool(x)) => Value::Bool(*x),
        (Kind::Int, Data::Num(Number::Int(x))) => Value::Int(*x),
        (Kind::Real, Data::Num(Number::Real(x))) if x.is_finite() => Value::Real(*x),
        (Kind::Money(unit), Data::Num(Number::Ratio(x))) if x.denominator() == 1 => {
            Value::Money { unit, minor: x.numerator() }
        }
        (Kind::Account(_), Data::Record(a)) if let [Data::Num(Number::Int(i))] = a.as_ref() => {
            Value::Account((*i).try_into().map_err(|_| Fault::Type)?)
        }
        _ => return Err(Fault::Type),
    })
}

pub struct Machines<'a> {
    revision: [u8; 32],
    kernels: &'a [RoutineKernelPlan],
    pub site: Option<millrace_source::SourceSpan>,
    machines: Vec<Machine<'a>>,
    ports: Vec<Option<Data>>,
    values: Vec<Data>,
}

impl<'a> Machines<'a> {
    pub fn prepare(
        revision: [u8; 32],
        programs: &'a [ProcedurePlan],
        kernels: &'a [RoutineKernelPlan],
    ) -> Result<Self, Fault> {
        if kernels
            .iter()
            .any(|k| k.program >= programs.len() || k.entries.len() != k.outputs.len() + 1)
        {
            return Err(Fault::Kernel);
        }

        let machines = programs
            .iter()
            .map(|p| Machine::prepare(p, Limits::default()).ok_or(Fault::Exhausted))
            .collect::<Result<_, _>>()?;

        Ok(Machines {
            revision,
            kernels,
            site: None,
            machines,
            ports: vec![],
            values: vec![],
        })
    }
}

impl Machines<'_> {
    fn demand(&mut self, entry: u32, inputs: &[Option<Value>], post: bool) -> Result<(), Fault> {
        self.site = None;
        self.ports.clear();
        self.ports.extend(inputs.iter().map(|v| v.map(internal)));

        let k = self.kernels.get(entry as usize).ok_or(Fault::Kernel)?;

        let entries = if post {
            std::slice::from_ref(&k.after)
        } else {
            &k.entries
        };

        self.machines[k.program]
            .activate_into(entries, &self.ports, &mut self.values)
            .map_err(|e| {
                self.site = e.site;

                match e.cause {
                    Cause::MissingPort(_) => Fault::Missing,
                    Cause::Contract | Cause::Static => Fault::Invariant,
                    Cause::Limit => Fault::Exhausted,
                    Cause::Numeric(_) => Fault::Numerical,
                    _ => Fault::Kernel,
                }
            })
    }
}

impl Kernels for Machines<'_> {
    fn revision(&self) -> [u8; 32] {
        self.revision
    }

    fn evaluate(&mut self, entry: u32, inputs: &[Option<Value>], results: &mut Vec<Value>) -> Result<(), Fault> {
        self.demand(entry, inputs, false)?;

        let k = &self.kernels[entry as usize];

        for (v, &kind) in self.values[1..].iter().zip(&k.outputs) {
            results.push(external(v, kind)?);
        }

        Ok(())
    }

    fn validate_post(&mut self, entry: u32, inputs: &[Option<Value>]) -> Result<(), Fault> {
        self.demand(entry, inputs, true)
    }
}
