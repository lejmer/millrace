//! Borrowed observations shared by all study output formats.
mod tables;

pub use tables::Tables;

mod human;
mod machine;
mod quantity;

use crate::{
    command::{OutputFormat, Presentation},
    driver::Result,
};
use millrace::{
    BoundModel, InputId,
    inference::Proof,
    study::{Budget, Capability, Case, Derivation, Finding, Read, Request, Study, StudyEvidence, Witnesses},
};
use millrace_diagnostics::Issue;
use millrace_frontend::Workspace;
use millrace_model_ir::study::Form;
use millrace_source::SourceSpan;
use millrace_symbols::Type;
use std::io::Write;

pub struct View<'a> {
    pub w: &'a Workspace,
    pub module: &'a str,
    pub name: &'a str,
    pub model: &'a BoundModel,
    pub study: &'a Study,
    pub capability: Capability,
    pub budget: Budget,
    pub resumed: bool,
}

impl<'a> View<'a> {
    fn expression(&self, id: millrace::ExpressionId) -> Option<&'a str> {
        self.expression_site(id).map(|site| self.text(site).trim())
    }

    fn expression_site(&self, id: millrace::ExpressionId) -> Option<SourceSpan> {
        self.w.expression_site(self.model, id)
    }

    fn text(&self, site: SourceSpan) -> &'a str {
        &self.w.source(site.source().file).expect("bound source").text()[site.range()]
    }

    fn literal(&self, id: InputId) -> Option<millrace_symbols::ScalarValue> {
        Workspace::study_literal(self.model, id)
    }

    fn port(&self, id: InputId) -> &'a str {
        self.model
            .ports
            .iter()
            .find_map(|(name, (input, _))| (*input == id).then_some(name.as_str()))
            .expect("declared study port")
    }

    fn ty(&self, read: Read) -> Option<&'a Type> {
        match read {
            Read::Port(i) => Some(&self.model.ports[self.port(i)].1),
            Read::Output(i) => self.model.outputs.values().find(|(id, _)| *id == i).map(|(_, ty)| ty),
            Read::Fixed(_) => None,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Item<'a> {
    Case(usize, &'a Case),
    Proof(&'a Proof, &'a Witnesses),
    Derivation(&'a Derivation),
}

pub use millrace_protocol::study::Outcome;

#[derive(serde::Serialize)]
pub struct Summary {
    pub eligible: usize,
    pub domain_complete: bool,
    pub finding: Outcome,
    pub cases: usize,
    pub excluded: usize,
    pub supports: usize,
    pub branches: Option<usize>,
    pub checkpoint: Option<String>,
}

impl Summary {
    pub fn new(report: &StudyEvidence) -> Self {
        Self {
            eligible: report.eligible,
            domain_complete: report.domain_complete,
            finding: report.finding.outcome(),
            cases: report.cases.len(),
            excluded: report.excluded,
            supports: 0,
            branches: None,
            checkpoint: None,
        }
    }
}

pub enum Output {
    Human(human::Human),
    Machine(machine::Machine),
}

impl Output {
    pub fn new(settings: &Presentation, renderer: &crate::report::Renderer, assumptions: bool, explain: bool) -> Self {
        match settings.format {
            OutputFormat::Human => {
                let paint = crate::presentation::style::Palette(renderer.stdout_colour != anstream::ColorChoice::Never);

                Self::Human(human::Human::new(settings, renderer.locale, paint, assumptions, explain))
            }
            format => Self::Machine(machine::Machine::new(format == OutputFormat::Jsonl)),
        }
    }

    pub fn begin(&mut self, out: &mut impl Write, v: &View<'_>, report: &StudyEvidence) -> Result<()> {
        match self {
            Self::Human(h) => h.begin(out, v, &report.finding, report.cases.len()),
            Self::Machine(m) => m.begin(out, v, &report.finding),
        }
    }

    pub fn item(&mut self, out: &mut impl Write, v: &View<'_>, item: Item<'_>) -> Result<()> {
        match self {
            Self::Human(h) => h.item(out, v, item),
            Self::Machine(m) => m.item(out, v, item),
        }
    }

    pub fn finish(self, out: &mut impl Write, v: &View<'_>, summary: &Summary, diagnostics: &[Issue]) -> Result<()> {
        match self {
            Self::Human(h) => h.finish(out, v, summary, diagnostics),
            Self::Machine(m) => m.finish(out, summary, diagnostics),
        }
    }
}
