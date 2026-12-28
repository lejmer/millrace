//! Public values are independent of VM layout, array strides and Rust Debug.
use millrace::{Data, Rational};
use millrace_numerics::{Array, Number, Shape};
pub use millrace_protocol::schema::ty;
use serde::{Serialize, Serializer, ser::SerializeMap};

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
            Data::Variant(v) => map.serialize_entry("variant", &format_args!("{}.{}", v.owner, v.label))?,
            Data::View(_) => map.serialize_entry("view", &true)?,
            Data::Collection(c) => {
                struct Entries<'a>(&'a millrace::Collection);

                impl Serialize for Entries<'_> {
                    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                        if self.0.map {
                            s.collect_seq(
                                self.0
                                    .entries
                                    .iter()
                                    .map(|e| (ValueRef(&e.key), e.value.as_ref().map(ValueRef))),
                            )
                        } else {
                            s.collect_seq(self.0.entries.iter().map(|e| ValueRef(&e.key)))
                        }
                    }
                }

                map.serialize_entry(
                    if c.map {
                        "map"
                    } else {
                        "set"
                    },
                    &Entries(c),
                )?;
            }
            Data::Absent => map.serialize_entry("none", &true)?,
            Data::Bool(v) => map.serialize_entry("bool", v)?,
            Data::List(items) => map.serialize_entry("list", &Fields(items))?,
            Data::Record(items) => map.serialize_entry("record", &Fields(items))?,
            Data::Bound(_) => map.serialize_entry("model", &true)?,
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
