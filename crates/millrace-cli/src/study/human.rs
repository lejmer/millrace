mod inputs;
mod solution;
mod source;
mod table;

use crate::presentation::{
    layout::{Layout, Names},
    style::Palette,
};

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
    layout: Layout,
    inputs: Names,
    outputs: Names,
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
    pub fn new(settings: &Presentation, locale: Locale, paint: Palette, assumptions: bool, explain: bool) -> Self {
        Self {
            locale,
            layout: Layout {
                width: crate::presentation::layout_width(settings.width),
                full_names: settings.full_names,
                paint,
            },
            inputs: Names::default(),
            outputs: Names::default(),
            verbose: settings.feedback.verbose > 0,
            quiet: settings.feedback.quiet,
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
        writeln!(out, "\n  {}", self.layout.paint.header(self.label(key)))?;

        Ok(())
    }

    fn field(&self, out: &mut impl Write, key: L, text: &str) -> Result<()> {
        let label = self.label(key);

        write!(out, "  {}", self.layout.paint.header(&label))?;
        self.layout.gap(out, 2, label.width(), label.width().max(12), text.width())?;

        match key {
            L::Scenario | L::Derive | L::Saved => writeln!(out, "{}", self.layout.paint.name(text))?,
            L::Steps => writeln!(out, "{}", self.layout.paint.value(text))?,
            _ => writeln!(out, "{text}")?,
        }

        Ok(())
    }

    fn predicate(&self, out: &mut impl Write, key: L, v: &View<'_>, site: millrace_source::SourceSpan) -> Result<()> {
        let snippet = source::snippet(self.layout.paint, v, site);
        let label = self.label(key);

        write!(out, "  {}", self.layout.paint.header(&label))?;
        self.layout.gap(out, 2, label.width(), label.width().max(12), snippet.width)?;
        writeln!(out, "{}", snippet.text)?;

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

            let label = self.label(kind);

            writeln!(
                out,
                "  {}{:pad$}  {}",
                self.layout.paint.header(&label),
                "",
                self.layout.paint.name(v.name),
                pad = 12usize.saturating_sub(label.width())
            )?;

            writeln!(out, "                {}", self.layout.paint.name(v.module))?;
            writeln!(out)?;

            for (scenario, _) in &s.inclusions {
                self.field(out, L::Scenario, &scenario.name)?;
            }

            let model = self.label(L::Model);

            write!(out, "  {}", self.layout.paint.header(&model))?;

            self.layout.gap(
                out,
                2,
                model.width(),
                model.width().max(12),
                s.model.name.width() + s.instance.width() + 3,
            )?;

            writeln!(
                out,
                "{} {}{}{}",
                self.layout.paint.name(&s.model.name),
                self.layout.paint.symbol("("),
                self.layout.paint.name(&s.instance),
                self.layout.paint.symbol(")")
            )?;

            for given in &s.filters {
                self.predicate(out, L::Given, v, given.site)?;
            }

            if let Some(target) = s.target {
                self.predicate(
                    out,
                    if s.form == Form::Hypothesis {
                        L::Expect
                    } else {
                        L::Target
                    },
                    v,
                    target.site,
                )?;
            }

            if let Request::Derive(i) = s.request {
                self.field(out, L::Derive, &format!("{}.{}", s.instance, v.port(i)))?;
            }
        }

        if self.premises && !v.model.premises.is_empty() {
            self.section(out, L::Premises)?;

            let labels = self.layout.names(v.model.premises.keys().cloned(), 4);
            let category = v.model.premises.values().map(|p| p.category.width()).max().unwrap_or_default();
            let paint = self.layout.paint;

            for (key, p) in labels.labels.iter().zip(v.model.premises.values()) {
                let revision = format!("r{}", p.revision);

                write!(out, "    {}", paint.name(key))?;

                self.layout
                    .gap(out, 4, key.width(), labels.width, category + revision.width() + 8)?;

                write!(
                    out,
                    "{}  {}{:pad$}  {}  {}",
                    paint.symbol("·"),
                    paint.value(&p.category),
                    "",
                    paint.symbol("·"),
                    paint.value(revision),
                    pad = category - p.category.width()
                )?;

                if let Some(origin) = &p.origin {
                    write!(
                        out,
                        "  {}  {}",
                        self.layout.paint.symbol("·"),
                        self.layout.paint.value(inline(origin))
                    )?;
                }

                writeln!(out)?;
                writeln!(out, "      {}", source::snippet(self.layout.paint, v, p.definition).text)?;
            }
        }

        if self.experiment && self.cases > 1 {
            self.section(out, L::Results)?;
        }

        if self.refuted {
            writeln!(out, "\n  {}", self.layout.paint.finding(self.label(L::Counterexample)))?;
        }

        self.prepare_columns(out, v)?;

        if matches!(finding, Finding::Frontier(_) | Finding::Derived(_)) {
            writeln!(out, "\n  {}", self.label(L::Conditional))?;
        }

        Ok(())
    }

    fn observed(&self, out: &mut impl Write, v: &View<'_>, case: &Case) -> Result<()> {
        let target = v.study.target.expect("refuted target");

        let read = |term: Term| -> Result<_> {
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

        let a = read(target.left)?;
        let b = read(target.right)?;
        let label = self.label(L::Evaluated);

        write!(out, "  {}", self.layout.paint.header(&label))?;

        self.layout.gap(
            out,
            2,
            label.width(),
            label.width().max(12),
            a.width() + b.width() + op.width() + 12,
        )?;

        writeln!(
            out,
            "{} {} {}  {}  {}",
            self.layout.paint.value(a),
            self.layout.paint.symbol(op),
            self.layout.paint.value(b),
            self.layout.paint.symbol("→"),
            self.layout.paint.value(false)
        )?;

        Ok(())
    }

    fn case(&self, out: &mut impl Write, v: &View<'_>, i: usize, c: &Case) -> Result<()> {
        if !self.experiment && !self.refuted && !self.verbose {
            return Ok(());
        }

        if self.cases > 1 {
            writeln!(
                out,
                "\n  {} {}",
                self.layout.paint.header(self.label(L::Case)),
                self.layout.paint.value(i + 1)
            )?;
        }

        self.bindings(out, v, &c.baseline.inputs, false)?;

        // A sweep already labels each row with its case and inputs.
        // Reserve comparison columns for paired observations.
        if self.experiment && self.cases > 1 && c.treatment.is_none() {
            for (i, (_, read, site)) in v.study.records.iter().enumerate() {
                let x = display(c.baseline.read(*read, *site)?, v.ty(*read), self.locale);

                write!(out, "    {} ", self.layout.paint.symbol("→"))?;

                self.outputs
                    .field(out, self.layout, 6, i, x.width(), self.layout.paint.value(&x))?;
            }

            return Ok(());
        }

        self.results(out, v, c)
    }

    pub fn item(&self, out: &mut impl Write, v: &View<'_>, item: Item<'_>) -> Result<()> {
        match item {
            Item::Case(i, c) => {
                if i < 16 || self.verbose {
                    self.case(out, v, i, c)?;
                } else if i == 16 && self.experiment {
                    self.layout.hint(out, 2, self.label(L::More))?;
                }
            }
            Item::Proof(proof, witnesses) => {
                write!(out, "\n    {}", self.layout.paint.symbol("{"))?;

                for (n, (i, _)) in proof.removals.iter().enumerate() {
                    if n != 0 {
                        write!(out, "{} ", self.layout.paint.symbol(","))?;
                    }

                    write!(out, "{}", self.layout.paint.name(&v.study.candidates[*i].name))?;
                }

                writeln!(out, "{}", self.layout.paint.symbol("}"))?;

                if self.explain || v.study.explain && !self.quiet {
                    for &(i, row) in &proof.removals {
                        writeln!(
                            out,
                            "      {} {}",
                            self.layout.paint.header(self.label(L::Remove)),
                            self.layout.paint.name(&v.study.candidates[i].name)
                        )?;

                        let inputs = witnesses.inputs(row).expect("verified witness");

                        self.bindings(out, v, &inputs, self.explain)?;
                    }
                }
            }
            Item::Derivation(d) => {
                if d.complete() {
                    self.section(out, L::Solution)?;
                    solution::write(self.layout.paint, out, v, d, self.locale)?;
                }

                if self.explain {
                    solution::steps(self.layout.paint, out, v, d, self.locale)?;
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
        let count = |key, n| format!("{}  {}", self.layout.paint.header(self.label(key)), self.layout.paint.value(n));
        let caution = |key| self.layout.paint.caution(self.label(key)).to_string();

        match s.finding {
            Outcome::Empty => parts.push(caution(L::Empty)),
            Outcome::Open => parts.push(caution(L::Open)),
            Outcome::Refuted => parts.push(self.layout.paint.finding(self.label(L::Refuted)).to_string()),
            Outcome::Entailed => parts.push(count(L::Entailed, s.cases)),
            Outcome::Records => parts.push(count(L::Cases, s.cases)),
            Outcome::Partial | Outcome::Supports => {
                if s.finding == Outcome::Partial {
                    parts.push(caution(L::Partial));
                }

                parts.push(format!(
                    "{} {}",
                    self.layout.paint.value(s.supports),
                    self.layout.paint.header(self.label(L::Supports))
                ));
            }
            Outcome::Derived => {}
        }

        if s.excluded > 0 {
            parts.push(count(L::Excluded, s.excluded));
        }

        if warnings > 0 {
            parts.push(count(L::Warnings, warnings));
        }

        if !parts.is_empty() {
            writeln!(out, "\n  {}", parts.join(&format!("  {}  ", self.layout.paint.symbol("·"))))?;
        }

        if v.capability == Capability::CounterexampleOnly && s.finding == Outcome::Open {
            writeln!(out, "\n  {}", self.label(L::Sampled))?;
        }

        if let Some(path) = &s.checkpoint {
            self.field(out, L::Saved, &inline(path))?;
        }

        Ok(())
    }
}
