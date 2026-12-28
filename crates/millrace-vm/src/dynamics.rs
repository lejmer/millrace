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
    marks: Vec<Option<Data>>,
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
                    use millrace_symbols::{Domain, Type, clocks::Primitive};

                    let domain = match d.primitive {
                        Primitive::Integer(..) => Domain::Int,
                        Primitive::Open | Primitive::Interval(..) => Domain::Real,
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

        Ok(Machines {
            revision,
            kernels,
            site: None,
            machines,
            marks: Default::default(),
        })
    }
}

impl Machines<'_> {
    fn demand(&mut self, entry: u32, inputs: Ports<'_>, outputs: Option<&mut Vec<Option<Value>>>) -> Result<(), Fault> {
        self.site = None;

        let k = self.kernels.get(entry as usize).ok_or(Fault::Kernel)?;
        let machine = &mut self.machines[k.program];
        let mut work = machine.begin_demands();
        let fault = std::cell::Cell::new(None);

        let marks = &mut self.marks;

        marks.clear();

        let mut demand = |id, values: &[Option<Data>]| {
            let port = |i: usize| {
                if let Some(Some(value)) = values.get(i) {
                    return Some(value.clone());
                }

                let read = if let Ok(j) = k.draws.binary_search_by_key(&i, |d| d.port) {
                    let d = k.draws[j];

                    (inputs.draw)(d.site, d.shared, d.primitive)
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
                demand(before, marks)?;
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
                    for draw in ports {
                        let value = (inputs.draw)(draw.site, draw.shared, draw.primitive)?;

                        if marks.len() <= draw.port {
                            marks.resize(draw.port + 1, None);
                        }

                        marks[draw.port] = Some(internal(value));
                    }

                    demand(d.entry, marks)?;
                    continue;
                }

                if let OutputShape::Mark(mark) = d.shape {
                    let data = transform(mark, inputs, &mut |i| demand(i, marks))?;
                    let slots = &mut *marks;

                    if slots.len() <= mark.port {
                        slots.resize(mark.port + 1, None)
                    }

                    slots[mark.port] = Some(data);
                }

                let value = demand(d.entry, marks)?;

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
            demand(k.after, marks)?;
        }

        Ok(())
    }
}

impl Kernels for Machines<'_> {
    fn revision(&self) -> [u8; 32] {
        self.revision
    }

    fn evaluate(&mut self, entry: u32, inputs: Ports<'_>, results: &mut Vec<Option<Value>>) -> Result<(), Fault> {
        self.demand(entry, inputs, Some(results))
    }

    fn validate_post(&mut self, entry: u32, inputs: Ports<'_>) -> Result<(), Fault> {
        self.demand(entry, inputs, None)
    }
}

fn transform(
    mark: millrace_execution_ir::dynamics::Mark,
    inputs: Ports<'_>,
    demand: &mut impl FnMut(usize) -> Result<Data, Fault>,
) -> Result<Data, Fault> {
    use millrace_symbols::clocks::{CreationLaw, Primitive};

    let [a, b, c] = mark.arguments;

    let choose = |probability| {
        let Data::Num(Number::Real(p)) = probability else {
            return Err(Fault::Type);
        };

        if !(0.0..=1.0).contains(&p) {
            return Err(Fault::Numerical);
        }

        let Value::Real(u) = (inputs.draw)(mark.site, mark.shared, Primitive::Open)? else {
            return Err(Fault::Kernel);
        };

        Ok(u < p)
    };

    Ok(match mark.law {
        CreationLaw::Bernoulli => Data::Bool(choose(demand(a)?)?),
        CreationLaw::Pick => {
            let low = demand(a)?;
            let high = demand(b)?;

            if choose(demand(c)?)? {
                high
            } else {
                low
            }
        }
        CreationLaw::UniformInt => {
            let (Data::Num(Number::Int(low)), Data::Num(Number::Int(high))) = (demand(a)?, demand(b)?) else {
                return Err(Fault::Type);
            };

            internal((inputs.draw)(mark.site, mark.shared, Primitive::Integer(low, high))?)
        }
    })
}
