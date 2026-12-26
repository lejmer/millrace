mod solution;
mod table;

use super::{
    Capability, Form, Item, Outcome, Presentation, Request, Result, Summary, View,
    quantity::{delta, display},
};
use millrace::{
    Cell, Comparison,
    study::{Case, Finding, Inputs, Producer, cell},
};
use millrace_diagnostics::{DiagnosticOutcome, Issue};
use millrace_messages::{Label as L, Locale};
use millrace_model_ir::study::{Arm, Term};
use std::io::Write;
use unicode_width::UnicodeWidthStr;

pub struct Human {
    locale: Locale,
    width: usize,
    verbose: bool,
    quiet: bool,
    premises: bool,
    explain: bool,
    refuted: bool,
    experiment: bool,
    cases: usize,
}

fn inline(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

impl Human {
    pub fn new(settings: &Presentation, locale: Locale, assumptions: bool, explain: bool) -> Self {
        let width = settings
            .width
            .or_else(|| terminal_size::terminal_size().map(|s| s.0.0))
            .unwrap_or(100);

        Self {
            locale,
            width: width.into(),
            verbose: settings.verbose > 0,
            quiet: settings.quiet,
            premises: assumptions,
            explain,
            refuted: false,
            experiment: false,
            cases: 0,
        }
    }

    fn label(&self, key: L) -> String {
        self.locale.label(key)
    }

    fn section(&self, out: &mut impl Write, key: L) -> Result<()> {
        writeln!(out, "\n  \x1b[1m{}\x1b[0m", self.label(key))?;

        Ok(())
    }

    fn field(&self, out: &mut impl Write, key: L, text: &str) -> Result<()> {
        let label = self.label(key);

        if label.width().max(12) + text.width() + 4 > self.width {
            writeln!(out, "  {label}\n    {text}")?;
        } else {
            writeln!(out, "  {label:<12}  {text}")?;
        }

        Ok(())
    }

    pub fn begin(&mut self, out: &mut impl Write, v: &View<'_>, finding: &Finding, cases: usize) -> Result<()> {
        self.cases = cases;

        let s = v.study;

        self.refuted = matches!(finding, Finding::Refuted);
        self.experiment = matches!(finding, Finding::Records);

        if !self.quiet {
            let kind = match s.form {
                Form::Experiment => L::Experiment,
                Form::Query => L::Query,
                Form::Hypothesis => L::Hypothesis,
            };

            writeln!(out, "  \x1b[1;34m{:<12}\x1b[0m  \x1b[1m{}\x1b[0m", self.label(kind), v.name)?;
            writeln!(out, "                \x1b[2m{}\x1b[0m", v.module)?;
            writeln!(out)?;

            for (scenario, _) in &s.inclusions {
                self.field(out, L::Scenario, &scenario.name)?;
            }

            self.field(out, L::Model, &format!("{} ({})", s.model.name, s.instance))?;

            for given in &s.filters {
                self.field(out, L::Given, &inline(v.text(given.site)))?;
            }

            if let Some(target) = s.target {
                self.field(
                    out,
                    if s.form == Form::Hypothesis {
                        L::Expect
                    } else {
                        L::Target
                    },
                    &inline(v.text(target.site)),
                )?;
            }

            if let Request::Derive(i) = s.request {
                self.field(out, L::Derive, &format!("{}.{}", s.instance, v.port(i)))?;
            }
        }

        if self.premises && !v.model.premises.is_empty() {
            self.section(out, L::Premises)?;

            for (name, p) in &v.model.premises {
                write!(out, "    {name}  ·  {}  ·  r{}", p.category, p.revision)?;

                if let Some(origin) = &p.origin {
                    write!(out, "  ·  {}", inline(origin))?;
                }

                writeln!(out)?;
                writeln!(out, "      {}", inline(v.text(p.definition)))?;
            }
        }

        if self.experiment && self.cases > 1 {
            self.section(out, L::Results)?;
        }

        if self.refuted {
            writeln!(out, "\n  \x1b[1;35m{}\x1b[0m", self.label(L::Counterexample))?;
        }

        if !self.quiet || self.refuted || self.explain {
            let mut changed = false;

            for (id, (p, site)) in &s.producers {
                if let Producer::Intervention { baseline, treatment } = p {
                    if !changed {
                        self.section(out, L::Intervention)?;
                        changed = true;
                    }

                    let key = v.port(*id);
                    let ty = Some(&v.model.ports[key].1);
                    let a = display(cell(*baseline, *site)?, ty, self.locale);
                    let b = display(cell(*treatment, *site)?, ty, self.locale);

                    if s.instance.width() + key.width() + a.width() + b.width() + 10 > self.width {
                        writeln!(out, "    {}.{key}\n      {a} → {b}", s.instance)?;
                    } else {
                        writeln!(out, "    {}.{key}  {a} → {b}", s.instance)?;
                    }
                }
            }

            let mut fixed = false;

            for (id, (p, site)) in &s.producers {
                if let Producer::Fixed(value) = p {
                    let span = s.declaration;

                    if !self.verbose
                        && !self.explain
                        && (span.source() != site.source() || !span.range().contains(&site.range().start))
                    {
                        continue;
                    }

                    if !fixed {
                        self.section(
                            out,
                            if self.verbose || self.explain {
                                L::Inputs
                            } else {
                                L::Conditions
                            },
                        )?;

                        fixed = true;
                    }

                    let key = v.port(*id);
                    let x = display(cell(*value, *site)?, Some(&v.model.ports[key].1), self.locale);

                    writeln!(out, "    {}.{key}  {x}", s.instance)?;
                }
            }
        }

        if matches!(finding, Finding::Frontier(_) | Finding::Derived(_)) {
            writeln!(out, "\n  {}", self.label(L::Conditional))?;
        }

        Ok(())
    }

    fn bindings(&self, out: &mut impl Write, v: &View<'_>, inputs: &Inputs, all: bool) -> Result<()> {
        for (key, (id, ty)) in &v.model.ports {
            if !all
                && !matches!(
                    v.study.producers.get(id),
                    Some((Producer::Set(_) | Producer::Interval { .. }, _))
                )
            {
                continue;
            }

            if let Some(value) = inputs.get(id) {
                let pad = if v.study.request == Request::Supports {
                    "        "
                } else {
                    "    "
                };

                writeln!(
                    out,
                    "{pad}{}.{key}  {}",
                    v.study.instance,
                    display(*value, Some(ty), self.locale)
                )?;
            }
        }

        Ok(())
    }

    fn observed(&self, out: &mut impl Write, v: &View<'_>, case: &Case) -> Result<()> {
        let target = v.study.target.expect("refuted target");

        let value = |term: Term| -> Result<_> {
            let trial = if term.arm == Arm::Treatment {
                case.treatment.as_ref().expect("evaluated treatment")
            } else {
                &case.baseline
            };

            let ty = v
                .ty(term.read)
                .or_else(|| v.ty(target.left.read))
                .or_else(|| v.ty(target.right.read));

            Ok(display(trial.read(term.read, target.site)?, ty, self.locale))
        };

        let op = match target.relation {
            Comparison::Equal => "==",
            Comparison::AtLeast => ">=",
            Comparison::Greater => ">",
            Comparison::Less => "<",
            Comparison::AtMost => "<=",
        };

        self.field(
            out,
            L::Evaluated,
            &format!("{} {op} {}  →  false", value(target.left)?, value(target.right)?),
        )
    }

    fn case(&self, out: &mut impl Write, v: &View<'_>, i: usize, c: &Case) -> Result<()> {
        if !self.experiment && !self.refuted && !self.verbose {
            return Ok(());
        }

        if self.cases > 1 {
            writeln!(out, "\n  {} {}", self.label(L::Case), i + 1)?;
        }

        self.bindings(out, v, &c.baseline.inputs, false)?;

        // A sweep already labels each row with its case and inputs.
        // Reserve comparison columns for paired observations.
        if self.experiment && self.cases > 1 && c.treatment.is_none() {
            for (key, read, site) in &v.study.records {
                let value = display(c.baseline.read(*read, *site)?, v.ty(*read), self.locale);

                if 8 + key.width() + value.width() > self.width {
                    writeln!(out, "    → {key}\n      {value}")?;
                } else {
                    writeln!(out, "    → {key}  {value}")?;
                }
            }

            return Ok(());
        }

        let paired = c.treatment.is_some();
        let mut rows = Vec::new();

        let mut append = |name: String, a: Cell, b: Option<Cell>, ty| {
            let mut row = vec![name, display(a, ty, self.locale)];

            if let Some(b) = b {
                row.push(display(b, ty, self.locale));
                row.push(delta(a, b, ty, self.locale));
            }

            rows.push(row);
        };

        if self.experiment {
            for (key, read, site) in &v.study.records {
                let a = c.baseline.read(*read, *site)?;
                let b = c.treatment.as_ref().map(|t| t.read(*read, *site)).transpose()?;

                append(key.clone(), a, b, v.ty(*read));
            }
        } else {
            for (key, (id, ty)) in &v.model.outputs {
                if let Some(a) = c.baseline.outputs.get(id) {
                    append(
                        format!("{}.{key}", v.study.instance),
                        *a,
                        c.treatment.as_ref().and_then(|t| t.outputs.get(id)).copied(),
                        Some(ty),
                    );
                }
            }
        }

        if self.refuted {
            writeln!(out)?;
            self.observed(out, v, c)?;
        }

        if rows.is_empty() {
            return Ok(());
        }

        if self.cases <= 1 {
            self.section(out, L::Results)?;
        }

        let headers = if paired {
            vec![L::Output, L::Baseline, L::Treatment, L::Change]
        } else {
            vec![L::Output, L::Value]
        };

        let headers: Vec<_> = headers.into_iter().map(|l| self.label(l)).collect();

        for row in &mut rows {
            row.resize(headers.len(), "—".into());
        }

        table::write(out, self.width, &headers, &rows)?;

        Ok(())
    }

    pub fn item(&self, out: &mut impl Write, v: &View<'_>, item: Item<'_>) -> Result<()> {
        match item {
            Item::Case(i, c) => {
                if i < 16 || self.verbose {
                    self.case(out, v, i, c)?;
                } else if i == 16 && self.experiment {
                    writeln!(out, "  {}", self.label(L::More))?;
                }
            }
            Item::Proof(proof, witnesses) => {
                let names: Vec<_> = proof
                    .removals
                    .iter()
                    .map(|(i, _)| v.study.candidates[*i].name.as_str())
                    .collect();

                writeln!(out, "\n    \x1b[35m{{{}}}\x1b[0m", names.join(", "))?;

                if self.explain || v.study.explain && !self.quiet {
                    for &(i, row) in &proof.removals {
                        writeln!(out, "      {} {}", self.label(L::Remove), v.study.candidates[i].name)?;

                        let inputs = witnesses.inputs(row).expect("verified witness");

                        self.bindings(out, v, &inputs, self.explain)?;
                    }
                }
            }
            Item::Derivation(d) => {
                if d.complete() {
                    self.section(out, L::Solution)?;
                    solution::write(out, v, d, self.locale)?;
                }

                if self.explain {
                    solution::steps(out, v, d, self.locale)?;
                } else if self.verbose {
                    self.field(out, L::Steps, &d.steps.len().to_string())?;
                }
            }
        }

        Ok(())
    }

    pub fn finish(self, out: &mut impl Write, v: &View<'_>, s: &Summary, diagnostics: &[Issue]) -> Result<()> {
        let warnings = diagnostics
            .iter()
            .filter(|d| d.kind.outcome() == DiagnosticOutcome::Warning)
            .count();

        let mut parts = vec![];

        match s.finding {
            Outcome::Empty => parts.push(self.label(L::Empty)),
            Outcome::Open => parts.push(self.label(L::Open)),
            Outcome::Refuted => parts.push(self.label(L::Refuted)),
            Outcome::Entailed => parts.push(format!("{}  {}", self.label(L::Entailed), s.cases)),
            Outcome::Records => parts.push(format!("{}  {}", self.label(L::Cases), s.cases)),
            Outcome::Partial | Outcome::Supports => {
                if s.finding == Outcome::Partial {
                    parts.push(self.label(L::Partial));
                }

                parts.push(format!("{} {}", s.supports, self.label(L::Supports)));
            }
            Outcome::Derived => {}
        }

        if s.excluded > 0 {
            parts.push(format!("{}  {}", self.label(L::Excluded), s.excluded));
        }

        if warnings > 0 {
            parts.push(format!("{}  {warnings}", self.label(L::Warnings)));
        }

        if !parts.is_empty() {
            let style = if matches!(s.finding, Outcome::Partial | Outcome::Open | Outcome::Empty) {
                33
            } else {
                35
            };

            writeln!(out, "\n  \x1b[1;{style}m{}\x1b[0m", parts.join("  ·  "))?;
        }

        if v.capability == Capability::CounterexampleOnly && s.finding == Outcome::Open {
            writeln!(out, "  {}", self.label(L::Sampled))?;
        }

        if let Some(path) = &s.checkpoint {
            self.field(out, L::Saved, &inline(path))?;
        }

        Ok(())
    }
}
