//! VM adapter for the backend contract. It receives no scheduler or ledger handles.
use crate::procedure::{Cause, Limits, Machine};
use millrace_backend::dynamics::{Kernels, Ports};
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::{
    dynamics::{OutputShape, RoutineKernelPlan},
    procedure::ProcedurePlan,
};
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
        Value::Account(i) => Data::Num(Number::Int(i64::try_from(i).expect("validated account index"))),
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
}

impl<'a> Machines<'a> {
    pub fn prepare(
        revision: [u8; 32],
        programs: &'a [ProcedurePlan],
        kernels: &'a [RoutineKernelPlan],
    ) -> Result<Self, Fault> {
        if kernels.iter().any(|k| {
            let Some(program) = programs.get(k.program) else {
                return true;
            };

            if k.draws.windows(2).any(|w| w[0].port >= w[1].port)
                || k.draws.iter().any(|d| {
                    use millrace_symbols::{Domain, Type};

                    let domain = if d.source.integer() {
                        Domain::Int
                    } else {
                        Domain::Real
                    };

                    program.ports.get(d.port) != Some(&Type::number(domain))
                })
            {
                return true;
            }

            let mut slot = 0;

            for d in &k.demands {
                let width = d.shape.width();

                let invalid = match &d.shape {
                    OutputShape::Sampler(ports) => {
                        ports.is_empty()
                            || programs
                                .get(k.program)
                                .is_none_or(|p| ports.iter().any(|draw| draw.port >= p.ports.len()))
                    }
                    _ => width == 0,
                };

                if invalid
                    || width > k.outputs.len() - slot
                    || d.guard.is_some_and(|j| j >= slot || k.outputs[j] != Kind::Bool)
                    || matches!(d.shape, OutputShape::Predicate) && k.outputs[slot] != Kind::Bool
                {
                    return true;
                }

                slot += width;
            }

            slot != k.outputs.len()
        }) {
            return Err(Fault::Kernel);
        }

        let machines = programs
            .iter()
            .map(|p| Machine::prepare(p, Limits::default()).ok_or(Fault::Exhausted))
            .collect::<Result<_, _>>()?;

        Ok(Machines { revision, kernels, site: None, machines })
    }
}

impl Machines<'_> {
    fn demand(
        &mut self,
        entry: usize,
        inputs: Ports<'_>,
        outputs: Option<&mut Vec<Option<Value>>>,
    ) -> Result<(), Fault> {
        self.site = None;

        let k = self.kernels.get(entry).ok_or(Fault::Kernel)?;
        let machine = &mut self.machines[k.program];
        let mut work = machine.begin_demands();
        let fault = std::cell::Cell::new(None);

        let mut demand = |id, local: &[millrace_execution_ir::dynamics::DrawPort]| {
            let port = |i: usize, bounds| {
                let draw = local.iter().find(|d| d.port == i).or_else(|| {
                    let j = k.draws.binary_search_by_key(&i, |d| d.port).ok()?;

                    Some(&k.draws[j])
                });

                let read = if let Some(d) = draw {
                    (inputs.draw)(d.site, d.shared, d.source.resolve(bounds)?)
                } else {
                    (inputs.read)(i)
                };

                match read {
                    Ok(v) => Some(internal(v)),
                    Err(e) => {
                        fault.set(Some(e));

                        None
                    }
                }
            };

            machine.demand(id, &port, &mut work).map_err(|e| {
                self.site = e.site;

                match e.cause {
                    Cause::MissingPort(_) => fault.get().unwrap_or(Fault::Missing),
                    Cause::Contract | Cause::Static => Fault::Invariant,
                    Cause::Limit => Fault::Exhausted,
                    Cause::Numeric(_) => Fault::Numerical,
                    _ => Fault::Kernel,
                }
            })
        };

        if let Some(results) = outputs {
            results.clear();

            if let Some(before) = k.before {
                demand(before, &[])?;
            }

            for d in &k.demands {
                let start = results.len();
                let end = start + d.shape.width();

                if let Some(i) = d.guard {
                    let Some(Value::Bool(active)) = results[i] else {
                        return Err(Fault::Kernel);
                    };

                    if !active {
                        let skipped = matches!(d.shape, OutputShape::Predicate).then_some(Value::Bool(false));

                        results.resize(end, skipped);
                        continue;
                    }
                }

                if let OutputShape::Sampler(ports) = &d.shape {
                    demand(d.entry, ports)?;
                    continue;
                }

                let value = demand(d.entry, &[])?;

                if let OutputShape::Event(width) = d.shape {
                    let Data::Record(fields) = value else {
                        return Err(Fault::Kernel);
                    };

                    if fields.len() != width {
                        return Err(Fault::Kernel);
                    }

                    for (field, &kind) in fields.iter().zip(&k.outputs[start..end]) {
                        results.push(Some(external(field, kind)?));
                    }
                } else {
                    results.push(Some(external(&value, k.outputs[start])?));
                }
            }
        } else {
            demand(k.after, &[])?;
        }

        Ok(())
    }
}

impl Kernels for Machines<'_> {
    fn configuration(&self) -> [u8; 32] {
        // All semantic inputs are already in the compiled revision.
        [0; 32]
    }

    fn revision(&self) -> [u8; 32] {
        self.revision
    }

    fn evaluate(&mut self, entry: usize, inputs: Ports<'_>, results: &mut Vec<Option<Value>>) -> Result<(), Fault> {
        self.demand(entry, inputs, Some(results))
    }

    fn validate_post(&mut self, entry: usize, inputs: Ports<'_>) -> Result<(), Fault> {
        self.demand(entry, inputs, None)
    }
}
