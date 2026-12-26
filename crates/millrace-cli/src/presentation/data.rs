//! Public values are independent of VM layout, array strides and Rust Debug.
use millrace::{Data, Rational};
use millrace_numerics::{Array, Number, Shape};
use millrace_symbols::{Axis, Domain, Type, UnitPower};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Value, json};

fn axis(a: &Axis) -> Value {
    match a {
        Axis::Labels(labels) => Value::Array(labels.iter().map(|b| json!(&*b.identity)).collect()),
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
        Type::Nominal(id, args) => {
            json!({"domain":"nominal","name":&**id,"arguments":args.iter().map(ty).collect::<Vec<_>>()})
        }
        Type::Pattern(fields) => json!({"domain":"pattern","fields":fields.iter().map(ty).collect::<Vec<_>>()}),
        Type::Callable(inputs, result) => {
            let inputs: Vec<_> = inputs
                .iter()
                .map(|(name, t, pos)| {
                    json!({
                        "name": &**name, "type": ty(t), "positional": pos
                    })
                })
                .collect();

            json!({"domain":"callable", "inputs": inputs, "result": ty(result)})
        }
        Type::Unit(b) => json!({"domain":"unit","name":&*b.identity,"dimension":&*b.dimension,"scale":b.scale}),
        Type::Axis(a) => json!({"domain":"axis","axis":axis(a)}),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Scalar {
    Int(i64),
    Ratio([i64; 2]),
    Real(f64),
    Complex([f64; 2]),
    ExactComplex([[i64; 2]; 2]),
}

fn pair(q: Rational) -> [i64; 2] {
    [q.numerator(), q.denominator()]
}

fn scalar(n: Number) -> Scalar {
    match n {
        Number::Int(i) => Scalar::Int(i),
        Number::Ratio(q) => Scalar::Ratio(pair(q)),
        Number::Real(r) => Scalar::Real(r),
        Number::Complex(r, i) => Scalar::Complex([r, i]),
        Number::ExactComplex(r, i) => Scalar::ExactComplex([pair(r), pair(i)]),
    }
}

struct Elements<'a>(&'a Array);

impl Serialize for Elements<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let (m, n) = self.0.shape().extents();

        s.collect_seq((0..m).flat_map(|i| (0..n).map(move |j| scalar(self.0.get(i, j).expect("in bounds")))))
    }
}

struct Fields<'a>(&'a [Data]);

impl Serialize for Fields<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.0.iter().map(ValueRef))
    }
}

pub struct ValueRef<'a>(pub &'a Data);

impl Serialize for ValueRef<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if let Data::Num(n) = self.0 {
            return scalar(*n).serialize(s);
        }

        let mut map = s.serialize_map(Some(1))?;

        match self.0 {
            Data::Bool(v) => map.serialize_entry("bool", v)?,
            Data::List(items) => map.serialize_entry("list", &Fields(items))?,
            Data::Record(items) => map.serialize_entry("record", &Fields(items))?,
            Data::Callable(_) => map.serialize_entry("callable", &true)?,
            Data::Array(a) => {
                #[derive(Serialize)]
                struct Payload<'a> {
                    shape: &'static str,
                    rows: usize,
                    columns: usize,
                    values: Elements<'a>,
                }

                let shape = match a.shape() {
                    Shape::Row(_) => "row",
                    Shape::Column(_) => "column",
                    Shape::Matrix(..) => "matrix",
                };

                let (rows, columns) = a.shape().extents();

                map.serialize_entry("array", &Payload { shape, rows, columns, values: Elements(a) })?;
            }
            Data::Num(_) => unreachable!(),
        }

        map.end()
    }
}
