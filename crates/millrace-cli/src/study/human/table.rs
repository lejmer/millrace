//! Project a single case into report rows.
use super::{Case, Cell, Human, L, Result, View, Write, delta, display};
use crate::presentation::table;

impl Human {
    pub(super) fn results(&self, out: &mut impl Write, v: &View<'_>, c: &Case) -> Result<()> {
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
            for (i, (_, read, site)) in v.study.records.iter().enumerate() {
                let a = c.baseline.read(*read, *site)?;
                let b = c.treatment.as_ref().map(|t| t.read(*read, *site)).transpose()?;

                append(self.outputs.labels[i].clone(), a, b, v.ty(*read));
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

        if !self.experiment {
            let names = self.layout.names(rows.iter_mut().map(|row| std::mem::take(&mut row[0])), 4);

            for (row, key) in rows.iter_mut().zip(names.labels) {
                row[0] = key;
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

        table::write(out, self.layout, &headers, &rows)?;

        Ok(())
    }
}
