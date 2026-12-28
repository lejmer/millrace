//! Projection of the same selected fields as the evaluator, before presentation.
use super::Target;
use crate::{
    dataset::{Options, sources},
    driver::Result,
    presentation::data::ty,
};
use millrace::Data;
use millrace_export::Publication;
use millrace_frontend::Workspace;
use millrace_numerics::{Certificate, Method, Number, Solution};
use millrace_results::{
    Cell::{self, *},
    table,
};
use millrace_source::SourceSpan;
use millrace_symbols::Type;
use serde_json::{Value, json};
use std::io;

pub(super) struct Tables {
    pub(super) output: Publication,
    command: &'static str,
    metadata: Value,
    next: u64,
}

pub(super) fn span(site: SourceSpan) -> [Cell<'static>; 3] {
    [
        U64(site.source().file.into()),
        U64(site.range().start as u64),
        U64(site.range().end as u64),
    ]
}

impl Tables {
    pub fn open(
        options: &Options,
        w: &Workspace,
        command: &'static str,
        target: Target<'_>,
        problem: Option<&str>,
    ) -> Result<Option<Box<Self>>> {
        if options.destination.is_none() {
            return Ok(None);
        }

        let mut schemas = vec![
            table!("bindings", "Selected ports and results", [binding_id], [], binding_id: U64, role: Utf8, name:
                Utf8, domain: Utf8, defaulted: Bool, file_id: U64, start: U64, end: U64),
            table!("values", "Scalar or compound node at a positional path", [binding_id, path, row_index,
                column_index], ["bindings"], binding_id: U64, path: Utf8, row_index: U64, column_index: U64,
                kind: Utf8, integer: I64 true, denominator: I64 true, imaginary_integer: I64 true,
                imaginary_denominator: I64 true, real: F64 true, imaginary: F64 true, boolean: Bool true,
                rows: U64 true, columns: U64 true, callable: U64 true, variant: Utf8 true),
        ];

        if command == "inspect" {
            schemas.extend(super::inspect::schemas());
        } else {
            schemas.extend([
                table!("solves", "Solver evidence with exact certificate bounds", [solve_id], [], solve_id: U64,
                    file_id: U64, start: U64, end: U64, method: Utf8, rows: U64, columns: U64, rank: U64,
                    warning: Bool, certificate: Utf8, cutoff_squared: Utf8 true, discarded_squared: Utf8 true,
                    condition_bound_squared: Utf8 true, epsilon: Utf8 true),
                table!("residuals", "Exact squared residual by right hand side", [solve_id, rhs], ["solves"],
                    solve_id: U64, rhs: U64, residual_squared: Utf8),
            ]);
        }

        let Some(output) = options.open(schemas, vec![])? else {
            return Ok(None);
        };

        let mut metadata = json!({"name":target.name,"module":target.module,"sources":sources(w),"types":[]});

        if let Some(kind) = problem {
            metadata["problem"] = json!(kind);
        }

        Ok(Some(Box::new(Self { output, command, metadata, next: 0 })))
    }

    pub fn finish(self, options: &Options) -> Result<()> {
        options.finish(self.output, self.command, "completed", self.metadata)
    }

    pub fn field(
        &mut self,
        role: &str,
        name: &str,
        site: SourceSpan,
        t: &Type,
        defaulted: bool,
        value: Option<&Data>,
    ) -> io::Result<()> {
        if !self.output.data.selected(0) {
            return Ok(());
        }

        let id = self.next;

        self.next += 1;

        let descriptor = ty(t);

        let [file, start, end] = span(site);

        self.output.data.push(
            0,
            &[
                U64(id),
                Text(role),
                Text(name),
                Text(descriptor["domain"].as_str().unwrap_or("unknown")),
                Bool(defaulted),
                file,
                start,
                end,
            ],
        )?;

        self.metadata["types"].as_array_mut().unwrap().push(descriptor);

        if self.output.data.selected(1)
            && let Some(value) = value
        {
            self.node(id, &mut String::new(), value)?;
        }

        Ok(())
    }

    fn node(&mut self, id: u64, path: &mut String, value: &Data) -> io::Result<()> {
        let mut row = [Null; 16];

        row[..4].copy_from_slice(&[U64(id), Text(path), U64(0), U64(0)]);

        match value {
            Data::Variant(v) => {
                let label = format!("{}.{}", v.owner, v.label);

                row[4] = Text("enum");
                row[15] = Text(&label);

                return self.output.data.push(1, &row);
            }
            Data::View(_) => row[4] = Text("view"),
            Data::Collection(c) => {
                use std::fmt::Write;

                row[4] = Text(if c.map {
                    "map"
                } else {
                    "set"
                });

                row[12] = U64(c.entries.len() as u64);
                self.output.data.push(1, &row)?;

                let len = path.len();

                for (i, e) in c.entries.iter().enumerate() {
                    write!(path, "/{i}/key").unwrap();
                    self.node(id, path, &e.key)?;
                    path.truncate(len);

                    if let Some(value) = &e.value {
                        write!(path, "/{i}/value").unwrap();
                        self.node(id, path, value)?;
                        path.truncate(len);
                    }
                }

                return Ok(());
            }
            Data::Absent => row[4] = Text("none"),
            Data::Bool(v) => {
                row[4] = Text("bool");
                row[11] = Bool(*v);
            }
            Data::Bound(_) => row[4] = Text("model"),
            Data::Callable(i) => {
                row[4] = Text("callable");
                row[14] = U64(*i as u64);
            }
            Data::Num(n) => number(&mut row, *n),
            Data::List(items) | Data::Record(items) => {
                row[4] = Text(if matches!(value, Data::List(_)) {
                    "list"
                } else {
                    "record"
                });

                row[12] = U64(items.len() as u64);
                self.output.data.push(1, &row)?;

                let len = path.len();

                for (i, item) in items.iter().enumerate() {
                    use std::fmt::Write;
                    write!(path, "/{i}").unwrap();
                    self.node(id, path, item)?;
                    path.truncate(len);
                }

                return Ok(());
            }
            Data::Array(a) => {
                let (m, n) = a.shape().extents();

                row[4] = Text("array");
                row[12] = U64(m as u64);
                row[13] = U64(n as u64);
                self.output.data.push(1, &row)?;

                for i in 0..m {
                    for j in 0..n {
                        row[2] = U64(i as u64 + 1);
                        row[3] = U64(j as u64 + 1);
                        number(&mut row, a.get(i, j).expect("in bounds"));
                        self.output.data.push(1, &row)?;
                    }
                }

                return Ok(());
            }
        }

        self.output.data.push(1, &row)
    }

    pub fn solves(&mut self, solves: &[(SourceSpan, Solution)]) -> io::Result<()> {
        if !self.output.data.selected(2) {
            return Ok(());
        }

        for (i, (site, s)) in solves.iter().enumerate() {
            let id = U64(i as u64);

            let [file, start, end] = span(*site);

            let method = match s.method {
                Method::PivotedLu => "pivoted_lu",
                Method::Greville => "greville",
                Method::Orthogonal => "orthogonal",
            };

            let mut bounds: [Option<String>; 4] = Default::default();

            let kind = match &s.certificate {
                Certificate::Algebraic => "algebraic",
                Certificate::Orthogonal { cutoff_squared, discarded_squared } => {
                    bounds[0] = Some(cutoff_squared.to_string());
                    bounds[1] = Some(discarded_squared.to_string());

                    "orthogonal"
                }
                Certificate::FullSpectrum { condition_bound_squared, epsilon } => {
                    bounds[2] = Some(condition_bound_squared.to_string());
                    bounds[3] = Some(epsilon.to_string());

                    "full_spectrum"
                }
            };

            let [a, b, c, d] = bounds.each_ref().map(|n| n.as_deref().map_or(Null, Text));

            self.output.data.push(
                2,
                &[
                    id,
                    file,
                    start,
                    end,
                    Text(method),
                    U64(s.shape.0 as u64),
                    U64(s.shape.1 as u64),
                    U64(s.rank as u64),
                    Bool(s.warning),
                    Text(kind),
                    a,
                    b,
                    c,
                    d,
                ],
            )?;

            for (j, r) in s.residual_squared.iter().enumerate() {
                self.output.data.push(3, &[id, U64(j as u64), Text(&r.to_string())])?;
            }
        }

        Ok(())
    }
}

fn number(row: &mut [Cell<'_>], n: Number) {
    row[4..].fill(Null);

    row[4] = Text(match n {
        Number::Int(i) => {
            row[5] = I64(i);

            "int"
        }
        Number::Real(r) => {
            row[9] = F64(r);

            "real"
        }
        Number::Complex(r, i) => {
            row[9] = F64(r);
            row[10] = F64(i);

            "complex"
        }
        Number::Ratio(q) => {
            row[5] = I64(q.numerator());
            row[6] = I64(q.denominator());

            "rational"
        }
        Number::ExactComplex(r, i) => {
            row[5] = I64(r.numerator());
            row[6] = I64(r.denominator());
            row[7] = I64(i.numerator());
            row[8] = I64(i.denominator());

            "exact_complex"
        }
    });
}
