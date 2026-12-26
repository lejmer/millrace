use super::{L, Locale, Result, View, Write};
use crate::{presentation::style::Palette, run::display};
use millrace::{Cell, DerivationRule as Rule, OperandIr, Relation, study::Derivation};

pub(super) fn write(paint: Palette, out: &mut impl Write, v: &View<'_>, d: &Derivation, locale: Locale) -> Result<()> {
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
                let name = guard_text(paint, v, guard);

                pending.push((
                    when_false,
                    format!(
                        "{prefix}{} {}{} {} ",
                        paint.symbol(locale.label(L::If)),
                        paint.symbol("!"),
                        name,
                        paint.symbol(locale.label(L::Then))
                    ),
                ));

                pending.push((
                    when_true,
                    format!(
                        "{prefix}{} {} {} ",
                        paint.symbol(locale.label(L::If)),
                        name,
                        paint.symbol(locale.label(L::Then))
                    ),
                ));
            }
            Rule::Known(v) => writeln!(out, "{prefix}{}", paint.value(v))?,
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

                write!(out, "{prefix}{} {} ", paint.name(v.port(id)), paint.symbol(cmp))?;

                let b = step.bound;

                if let Some(p) = d.parameter.filter(|_| b.coefficient.numerator() != 0) {
                    if b.offset.numerator() != 0 {
                        write!(out, "{} {} ", paint.value(display(Cell::Ratio(b.offset))), paint.symbol("+"))?
                    }

                    if b.coefficient.numerator() == 1 {
                        writeln!(
                            out,
                            "{} {} {}",
                            paint.name(v.port(p)),
                            paint.symbol("/"),
                            paint.value(b.coefficient.denominator())
                        )?
                    } else {
                        writeln!(
                            out,
                            "{} {} {}",
                            paint.name(v.port(p)),
                            paint.symbol("*"),
                            paint.value(display(Cell::Ratio(b.coefficient)))
                        )?
                    }
                } else {
                    writeln!(out, "{}", paint.value(display(Cell::Ratio(b.offset))))?
                }
            }
            Rule::Both(a, b) | Rule::Either(a, b) => {
                let op = if matches!(step.rule, Rule::Either(..)) {
                    locale.label(L::Or)
                } else {
                    locale.label(L::And)
                };

                pending.push((b, format!("{prefix}{} ", paint.symbol(op))));
                pending.push((a, prefix));
            }
            Rule::Open(_) => writeln!(out, "{prefix}{}", locale.label(L::Guard))?,
        }
    }

    Ok(())
}

fn guard_text(paint: Palette, v: &View<'_>, guard: OperandIr) -> String {
    let name = operand(paint, v, guard);

    if name.contains(' ') {
        format!("({name})")
    } else {
        name
    }
}

fn operand(paint: Palette, v: &View<'_>, arg: OperandIr) -> String {
    match arg {
        OperandIr::Input(id) => {
            if let Some(literal) = v.literal(id)
                && let Ok(cell) = millrace::study::cell(literal, v.study.site)
            {
                paint.value(display(cell)).to_string()
            } else {
                v.model
                    .ports
                    .iter()
                    .find(|(_, x)| x.0 == id)
                    .map(|(key, _)| paint.name(key).to_string())
                    .unwrap_or_else(|| format!("#{}", id.0))
            }
        }
        OperandIr::Expression(id) => v
            .expression_site(id)
            .map(|site| super::source::snippet(paint, v, site).text)
            .unwrap_or_else(|| format!("#{}", id.0)),
    }
}

/// Use source spans where available. Step numbers are local to the proof.
pub(super) fn steps(paint: Palette, out: &mut impl Write, v: &View<'_>, d: &Derivation, locale: Locale) -> Result<()> {
    writeln!(
        out,
        "\n  {}  {}  {}  {}",
        paint.header(locale.label(L::Steps)),
        paint.value(d.steps.len()),
        paint.symbol("·"),
        locale.label(L::Storage)
    )?;

    for (i, s) in d.steps.iter().enumerate() {
        let relation = match s.relation {
            Relation::AtLeast => ">=",
            Relation::AtMost => "<=",
            Relation::Less => "<",
            Relation::Greater => ">",
        };

        let x = operand(paint, v, s.operand);
        let b = s.bound;
        let mut rhs = paint.value(display(Cell::Ratio(b.offset))).to_string();

        if let Some(id) = d.parameter.filter(|_| b.coefficient.numerator() != 0) {
            rhs.push_str(&format!(
                " {} {} {} {}",
                paint.symbol("+"),
                paint.name(v.port(id)),
                paint.symbol("×"),
                paint.value(display(Cell::Ratio(b.coefficient)))
            ));
        }

        let rule = match s.rule {
            Rule::Equivalent(j) => format!("{} [{j}]", paint.symbol("→")),
            Rule::Select { guard, when_true, when_false } => {
                let name = guard_text(paint, v, guard);

                format!(
                    "{} {} {} [{when_true}] {} [{when_false}]",
                    locale.label(L::If),
                    name,
                    paint.symbol("→"),
                    paint.symbol("/")
                )
            }
            Rule::Both(a, b) => format!("[{a}] {} [{b}]", locale.label(L::And)),
            Rule::Either(a, b) => format!("[{a}] {} [{b}]", locale.label(L::Or)),
            Rule::Input => paint.header(locale.label(L::Solution)).to_string(),
            Rule::Known(known) => paint.value(known).to_string(),
            Rule::Open(_) => locale.label(L::Open),
        };

        let relation = paint.symbol(relation);
        let dot = paint.symbol("·");

        if x.contains(' ') {
            writeln!(out, "    [{i}]  ({x}) {relation} {rhs}  {dot}  {rule}")?;
        } else {
            writeln!(out, "    [{i}]  {x} {relation} {rhs}  {dot}  {rule}")?;
        }
    }

    Ok(())
}
