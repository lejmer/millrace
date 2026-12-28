use super::{Report, Target, report::Location};
use crate::{
    driver::Result,
    presentation::{
        data::{ValueRef, ty},
        quantity,
    },
};
use millrace::{BoundModel, Cell, Data, InputId, RootId};
use millrace_frontend::Evaluation;
use millrace_messages::Label as L;
use millrace_numerics::Number;
use millrace_source::SourceSpan;
use millrace_symbols::Type;
use millrace_syntax::{Kind, SyntaxNode};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};
use unicode_width::UnicodeWidthStr;

pub(super) enum Mode<'a> {
    Inspect(Option<&'a str>),
    Run(&'a BTreeMap<RootId, Data>),
}

#[derive(Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Role {
    Input,
    Parameter,
    Observation,
    Output,
    Result,
}

impl Role {
    fn heading(self) -> L {
        match self {
            Self::Input => L::Inputs,
            Self::Parameter => L::Parameters,
            Self::Observation => L::Observations,
            Self::Output => L::Outputs,
            Self::Result => L::Results,
        }
    }
}

struct Field<'a> {
    role: Role,
    name: &'a str,
    site: SourceSpan,
    declared: &'a str,
    ty: &'a Type,
    value: Option<&'a Data>,
    defaulted: bool,
}

fn declared(node: SyntaxNode<'_>) -> &str {
    node.child(Kind::Type).map_or("", |t| t.text().trim())
}

#[derive(Serialize)]
struct Record<'a> {
    kind: Role,
    name: &'a str,
    source: Location<'a>,
    declared: &'a str,
    #[serde(rename = "type")]
    ty: serde_json::Value,
    defaulted: bool,
    value: Option<ValueRef<'a>>,
}

impl Report<'_> {
    pub fn solved(
        mut self,
        out: &mut impl Write,
        target: Target<'_>,
        solution: &millrace_host::computation::Solution,
    ) -> Result<Vec<millrace_diagnostics::Issue>> {
        self.begin_problem(out, "eval", L::Evaluation, target, Some(&solution.problem))?;

        let fields = solution
            .fields
            .iter()
            .map(|value| Field {
                role: Role::Result,
                name: value.name,
                site: target.site,
                declared: "",
                ty: &value.ty,
                value: Some(&value.value),
                defaulted: false,
            })
            .collect::<Vec<_>>();

        self.group(out, &fields, false)?;

        self.finish(out, &[], false, fields.len())
    }

    pub fn evaluated(
        mut self,
        out: &mut impl Write,
        target: Target<'_>,
        result: &Evaluation,
        evidence: bool,
    ) -> Result<Vec<millrace_diagnostics::Issue>> {
        self.begin(out, "eval", L::Evaluation, target)?;

        self.group(
            out,
            &[Field {
                role: Role::Result,
                name: target.name,
                site: target.site,
                declared: declared(target.def),
                ty: &result.ty,
                value: Some(&result.value),
                defaulted: false,
            }],
            false,
        )?;

        self.finish(out, &result.solves, evidence, 1)
    }

    pub(super) fn interface(
        &mut self,
        out: &mut impl Write,
        target: Target<'_>,
        model: &BoundModel,
        inputs: &BTreeMap<InputId, Data>,
        supplied: &BTreeSet<&str>,
        mode: Mode<'_>,
    ) -> io::Result<()> {
        let inspect = matches!(mode, Mode::Inspect(_));

        let declarations: BTreeMap<_, _> = target
            .def
            .parts()
            .filter(|n| matches!(n.kind(), Kind::Input | Kind::ParameterPort | Kind::Observation | Kind::Output))
            .filter_map(|n| Some((n.name()?.text(), n)))
            .collect();

        if inspect || !self.quiet || self.stream.is_some() || self.tables.is_some() {
            let mut ports = [vec![], vec![], vec![]];

            for (name, (id, ty)) in &model.ports {
                let node = declarations.get(name.as_str()).copied();

                let (group, role) = match node.map(|n| n.kind()) {
                    Some(Kind::ParameterPort) => (1, Role::Parameter),
                    Some(Kind::Observation) => (2, Role::Observation),
                    _ => (0, Role::Input),
                };

                let value = inputs.get(id).or_else(|| model.computation.as_ref()?.defaults.get(id));

                if !inspect && value.is_none() {
                    continue;
                }

                ports[group].push(Field {
                    role,
                    name,
                    site: model.port_sites[id],
                    declared: node.map_or("", declared),
                    ty,
                    value,
                    defaulted: value.is_some() && !supplied.contains(name.as_str()),
                });
            }

            for group in ports {
                self.group(out, &group, inspect)?;
            }
        }

        let mut outputs = vec![];

        for (name, (id, ty)) in &model.outputs {
            let value = match mode {
                Mode::Inspect(Some(selection)) if selection != name => continue,
                Mode::Inspect(_) => None,
                Mode::Run(values) => match values.get(id) {
                    Some(v) => Some(v),
                    None => continue,
                },
            };

            let node = declarations.get(name.as_str()).copied();

            outputs.push(Field {
                role: Role::Output,
                name,
                site: node.and_then(|n| n.name()).map_or(target.site, |n| n.span()),
                declared: node.map_or("", declared),
                ty,
                value,
                defaulted: false,
            });
        }

        self.group(out, &outputs, inspect)
    }

    fn group(&mut self, out: &mut impl Write, fields: &[Field<'_>], inspect: bool) -> io::Result<()> {
        let Some(first) = fields.first() else {
            return Ok(());
        };

        if let Some(tables) = &mut self.tables {
            for field in fields {
                let role = match field.role {
                    Role::Input => "input",
                    Role::Parameter => "parameter",
                    Role::Observation => "observation",
                    Role::Output => "output",
                    Role::Result => "result",
                };

                tables.field(role, field.name, field.site, field.ty, field.defaulted, field.value)?;
            }

            if self.quiet && !inspect && self.stream.is_none() && !matches!(first.role, Role::Output | Role::Result) {
                return Ok(());
            }
        }

        if let Some(stream) = &mut self.stream {
            for field in fields {
                let source = Location::new(self.w, field.site);

                stream.emit(
                    out,
                    Record {
                        kind: field.role,
                        name: field.name,
                        source,
                        declared: field.declared,
                        ty: ty(field.ty),
                        defaulted: field.defaulted,
                        value: field.value.map(ValueRef),
                    },
                )?;
            }

            return Ok(());
        }

        if !self.quiet {
            self.section(out, first.role.heading())?;
        } else if self.after_preview {
            // Quiet inspection has no section headings to supply the gap.
            writeln!(out)?;
        }

        let layout = self.layout;
        let names = layout.names(fields.iter().map(|f| f.name.to_owned()), 4);

        let mut previewed = false;

        for (i, field) in fields.iter().enumerate() {
            previewed |= self.field(out, field, inspect, &names, i)?;
        }

        if previewed {
            layout.hint(out, 4, self.locale.label(L::Preview))?;
        }

        self.after_preview = previewed;

        Ok(())
    }

    /// Write the complete field and report whether its value was abbreviated.
    fn field(
        &self,
        out: &mut impl Write,
        f: &Field<'_>,
        inspect: bool,
        names: &crate::presentation::layout::Names,
        i: usize,
    ) -> io::Result<bool> {
        let layout = self.layout;
        let paint = layout.paint;
        let compact = self.quiet;
        let name = &names.labels[i];

        let datatype = if inspect || self.verbose || f.role == Role::Result {
            f.declared
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .replace(char::is_control, "")
        } else {
            String::new()
        };

        let (value, preview) = match f.value {
            Some(v) => self.value(v, f.ty),
            None => (String::new(), false),
        };

        let width = if inspect {
            datatype.width()
                + if f.value.is_some() {
                    3 + value.width()
                } else {
                    0
                }
        } else {
            value.width()
        };

        let mut end = 4 + names.width + 2 + width;

        if compact && inspect {
            let keyword = match f.role {
                Role::Parameter => "param",
                Role::Observation => "obs",
                Role::Input => "in",
                Role::Output => "out",
                Role::Result => unreachable!(),
            };

            write!(out, "{} {}{} ", paint.header(keyword), paint.name(f.name), paint.symbol(":"))?;
        } else if compact {
            write!(out, "{} {} ", paint.name(f.name), paint.symbol("="))?;
        } else {
            write!(out, "    {}", paint.name(name))?;
            layout.gap(out, 4, name.width(), names.width, width)?;
        }

        if inspect {
            write!(out, "{}", paint.value(&datatype))?;

            if f.value.is_some() {
                write!(out, " {} ", paint.symbol("="))?;
            }
        }

        if let Some(v) = f.value {
            if preview && self.verbose {
                write!(out, "{}", paint.value(v))?;
                write!(out, "{}", paint.value(self.suffix(f.ty)))?;
            } else {
                write!(out, "{}", paint.value(value))?;
            }
        }

        if !compact && !inspect {
            if f.defaulted {
                let default = self.locale.label(L::Default);

                end += 2 + default.width();

                write!(
                    out,
                    "{}{}",
                    if end > layout.width {
                        "\n      "
                    } else {
                        "  "
                    },
                    paint.symbol(default)
                )?;
            }

            if (f.role == Role::Result || self.verbose) && !datatype.is_empty() {
                end += 5 + datatype.width();

                if end > layout.width || preview {
                    write!(out, "\n      {}", paint.value(&datatype))?;
                } else {
                    write!(out, "  {}  {}", paint.symbol("·"), paint.value(&datatype))?;
                }
            }
        }

        if self.verbose && f.role != Role::Result {
            let site = self.location(f.site).to_string();

            if end + 5 + site.width() > layout.width || preview {
                write!(out, "\n      {}", paint.value(site))?;
            } else {
                write!(out, "  {}  {}", paint.symbol("·"), paint.value(site))?;
            }
        }

        writeln!(out)?;

        Ok(preview && !self.verbose)
    }

    fn value(&self, value: &Data, t: &Type) -> (String, bool) {
        let number = match value {
            Data::Num(Number::Int(i)) => Some(Cell::Int(*i)),
            Data::Num(Number::Ratio(q)) => Some(Cell::Ratio(*q)),
            Data::Array(a) => {
                let (m, n) = a.shape().extents();

                if m.saturating_mul(n.max(1)) > 16 {
                    if self.verbose {
                        return (String::new(), true);
                    }

                    let preview = (0..4.min(m.saturating_mul(n)))
                        .map(|k| a.get(k / n, k % n).unwrap().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");

                    return (format!("{m} × {n}  [{preview}, …]{}", self.suffix(t)), true);
                }

                None
            }
            Data::List(a) | Data::Record(a) if !small(a, &mut 16) => return (format!("[…] × {}", a.len()), true),
            _ => None,
        };

        if let Some(number) = number {
            return (quantity::display(number, Some(t), self.locale), false);
        }

        (format!("{value}{}", self.suffix(t)), false)
    }

    fn suffix(&self, t: &Type) -> String {
        let scalar = match t {
            Type::Vector(t, ..) | Type::Matrix(t, ..) => t.as_ref(),
            _ => t,
        };

        if let Type::Number(_, m) = scalar
            && !m.0.is_empty()
        {
            let unit = quantity::unit(self.locale, m, false);

            if m.scale() == Some(0) {
                return format!(" {unit}");
            }

            return format!(" {} ({unit})", self.locale.label(L::Storage));
        }

        String::new()
    }
}

// A short outer list can contain a very large array or nested record.
fn small(items: &[Data], remaining: &mut usize) -> bool {
    for item in items {
        let cost = match item {
            Data::Array(array) => {
                let (m, n) = array.shape().extents();

                m.saturating_mul(n.max(1)).max(1)
            }
            _ => 1,
        };

        if cost > *remaining {
            return false;
        }

        *remaining -= cost;

        if let Data::List(fields) | Data::Record(fields) = item
            && !small(fields, remaining)
        {
            return false;
        }
    }

    true
}
