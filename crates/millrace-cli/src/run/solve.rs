use super::Report;
use crate::driver::Result;
use millrace_diagnostics::Issue;
use millrace_messages::Label as L;
use millrace_numerics::{Certificate, Method, Solution};
use millrace_source::SourceSpan;
use serde_json::json;
use std::io::Write;

impl Report<'_> {
    pub(super) fn finish(
        mut self,
        out: &mut impl Write,
        solves: &[(SourceSpan, Solution)],
        evidence: bool,
        outputs: usize,
    ) -> Result<Vec<Issue>> {
        if let Some(mut tables) = self.tables.take() {
            tables.solves(solves)?;
            tables.finish(self.options)?;
        }

        let warnings: Vec<_> = millrace_frontend::warnings(solves).collect();

        if let Some(mut stream) = self.stream.take() {
            for (site, s) in solves {
                let certificate = match &s.certificate {
                    Certificate::Algebraic => json!({"kind":"algebraic"}),
                    Certificate::Orthogonal { cutoff_squared, discarded_squared } => json!({
                        "kind":"orthogonal","cutoff_squared":cutoff_squared.to_string(),"discarded_squared":discarded_squared.to_string()
                    }),
                    Certificate::FullSpectrum { condition_bound_squared, epsilon } => json!({
                        "kind":"full_spectrum","condition_bound_squared":condition_bound_squared.to_string(),"epsilon":epsilon.to_string()
                    }),
                };

                let method = match s.method {
                    Method::PivotedLu => "pivoted_lu",
                    Method::Greville => "greville",
                    Method::Orthogonal => "orthogonal",
                };

                stream.emit(
                    out,
                    json!({
                        "kind":"solve","source":self.location(*site),"method":method,"version":1,"shape":s.shape,
                        "rank":s.rank,"warning":s.warning,"certificate":certificate,
                        "residual_squared":s.residual_squared.iter().map(ToString::to_string).collect::<Vec<_>>(),
                    }),
                )?;
            }

            stream.finish(out, json!({"outputs":outputs,"solves":solves.len(),"warnings":warnings.len()}))?;
        } else if evidence || self.verbose {
            let paint = self.layout.paint;

            for (index, (site, s)) in solves.iter().enumerate() {
                let method = match s.method {
                    Method::PivotedLu => L::PivotedLu,
                    Method::Greville => L::Greville,
                    Method::Orthogonal => L::Orthogonal,
                };

                write!(
                    out,
                    "\n  {} {}",
                    paint.header(self.locale.label(L::Solve)),
                    paint.value(index + 1)
                )?;

                if s.warning {
                    write!(out, "  {}", paint.caution(self.locale.label(L::RankLoss)))?;
                }

                writeln!(out)?;

                self.fields(
                    out,
                    &[
                        (L::Source, self.location(*site).to_string()),
                        (L::Method, format!("{} v1", self.locale.label(method))),
                        (L::Shape, format!("{} × {}", s.shape.0, s.shape.1)),
                        (L::Rank, s.rank.to_string()),
                        (
                            L::Residuals,
                            s.residual_squared
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(", "),
                        ),
                    ],
                )?;
            }
        } else if !self.quiet && !solves.is_empty() {
            writeln!(out)?;
            self.fields(out, &[(L::Solves, solves.len().to_string())])?;
            self.layout.hint(out, 4, self.locale.label(L::Evidence))?;
        }

        Ok(warnings)
    }
}
