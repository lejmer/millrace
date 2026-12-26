use super::{L, Locale, Result, View, Write};
use crate::run::display;
use millrace::{Cell, DerivationRule as Rule, OperandIr, Relation, study::Derivation};

pub(super) fn write(out: &mut impl Write, v: &View<'_>, d: &Derivation, locale: Locale) -> Result<()> {
    if let millrace::study::Request::Derive(variable) = v.study.request
        && std::iter::once(variable)
            .chain(d.parameter)
            .any(|id| matches!(&v.model.ports[v.port(id)].1,millrace_symbols::Type::Number(_,m) if m.scale()!=Some(0)))
    {
        writeln!(out, "    ({})", locale.label(L::Storage))?;
    }

    let mut pending = vec![(0, String::from("    "))];

    while let Some((i, prefix)) = pending.pop() {
        let step = d.steps[i];

        match step.rule {
            Rule::Equivalent(j) => pending.push((j, prefix)),
            Rule::Select { guard, when_true, when_false } => {
                let name = guard_text(v, guard);

                pending.push((
                    when_false,
                    format!("{prefix}{} !{} {} ", locale.label(L::If), name, locale.label(L::Then)),
                ));

                pending.push((
                    when_true,
                    format!("{prefix}{} {} {} ", locale.label(L::If), name, locale.label(L::Then)),
                ));
            }
            Rule::Known(v) => writeln!(out, "{prefix}{v}")?,
            Rule::Input => {
                let OperandIr::Input(id) = step.operand else {
                    unreachable!()
                };

                let cmp = match step.relation {
                    Relation::AtLeast => ">=",
                    Relation::AtMost => "<=",
                    Relation::Less => "<",
                    Relation::Greater => ">",
                };

                write!(out, "{prefix}{} {cmp} ", v.port(id))?;

                let b = step.bound;

                if let Some(p) = d.parameter.filter(|_| b.coefficient.numerator() != 0) {
                    if b.offset.numerator() != 0 {
                        write!(out, "{} + ", display(Cell::Ratio(b.offset)))?
                    }

                    if b.coefficient.numerator() == 1 {
                        writeln!(out, "{} / {}", v.port(p), b.coefficient.denominator())?
                    } else {
                        writeln!(out, "{} * {}", v.port(p), display(Cell::Ratio(b.coefficient)))?
                    }
                } else {
                    writeln!(out, "{}", display(Cell::Ratio(b.offset)))?
                }
            }
            Rule::Both(a, b) | Rule::Either(a, b) => {
                let op = if matches!(step.rule, Rule::Either(..)) {
                    locale.label(L::Or)
                } else {
                    locale.label(L::And)
                };

                pending.push((b, format!("{prefix}{op} ")));
                pending.push((a, prefix));
            }
            Rule::Open(_) => writeln!(out, "{prefix}{}", locale.label(L::Guard))?,
        }
    }

    Ok(())
}

fn guard_text(v: &View<'_>, guard: OperandIr) -> String {
    let name = operand(v, guard);

    if name.contains(' ') {
        format!("({name})")
    } else {
        name
    }
}

fn operand(v: &View<'_>, arg: OperandIr) -> String {
    match arg {
        OperandIr::Input(id) => {
            if let Some(value) = v.literal(id)
                && let Ok(cell) = millrace::study::cell(value, v.study.site)
            {
                display(cell)
            } else {
                v.model
                    .ports
                    .iter()
                    .find(|(_, x)| x.0 == id)
                    .map(|(key, _)| key.clone())
                    .unwrap_or_else(|| format!("#{}", id.0))
            }
        }
        OperandIr::Expression(id) => v.expression(id).map(super::inline).unwrap_or_else(|| format!("#{}", id.0)),
    }
}

/// Use source spans where available. Step numbers are local to the proof.
pub(super) fn steps(out: &mut impl Write, v: &View<'_>, d: &Derivation, locale: Locale) -> Result<()> {
    writeln!(
        out,
        "\n  {}  {}  ·  {}",
        locale.label(L::Steps),
        d.steps.len(),
        locale.label(L::Storage)
    )?;

    for (i, s) in d.steps.iter().enumerate() {
        let relation = match s.relation {
            Relation::AtLeast => ">=",
            Relation::AtMost => "<=",
            Relation::Less => "<",
            Relation::Greater => ">",
        };

        let x = operand(v, s.operand);
        let b = s.bound;
        let mut rhs = display(Cell::Ratio(b.offset));

        if let Some(id) = d.parameter.filter(|_| b.coefficient.numerator() != 0) {
            rhs.push_str(&format!(" + {} × {}", v.port(id), display(Cell::Ratio(b.coefficient))));
        }

        let rule = match s.rule {
            Rule::Equivalent(j) => format!("→ [{j}]"),
            Rule::Select { guard, when_true, when_false } => {
                let name = guard_text(v, guard);

                format!("{} {} → [{when_true}] / [{when_false}]", locale.label(L::If), name)
            }
            Rule::Both(a, b) => format!("[{a}] {} [{b}]", locale.label(L::And)),
            Rule::Either(a, b) => format!("[{a}] {} [{b}]", locale.label(L::Or)),
            Rule::Input => locale.label(L::Solution),
            Rule::Known(value) => value.to_string(),
            Rule::Open(_) => locale.label(L::Open),
        };

        if x.contains(' ') {
            writeln!(out, "    [{i}]  ({x}) {relation} {rhs}  ·  {rule}")?;
        } else {
            writeln!(out, "    [{i}]  {x} {relation} {rhs}  ·  {rule}")?;
        }
    }

    Ok(())
}
