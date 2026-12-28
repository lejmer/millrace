use super::{Human, Inputs, L, Producer, Request, Result, View, Write, cell, display};
use unicode_width::UnicodeWidthStr;

impl Human {
    pub(super) fn prepare_columns(&mut self, out: &mut impl Write, v: &View<'_>) -> Result<()> {
        let s = v.study;
        let cases = self.cases;

        // Prepare the visible name columns once for every case and witness.
        let show = !self.quiet || self.refuted || self.explain;
        let inherited = self.verbose || self.explain;
        let witness = s.request == Request::Supports;

        let columns = v.model.ports.iter().map(|(key, (id, _))| {
            let visible = match s.producers.get(id) {
                Some((Producer::Fixed(_), site)) => {
                    show && (inherited
                        || s.declaration.source() == site.source()
                            && s.declaration.range().contains(&site.range().start))
                }
                Some((Producer::Intervention { .. }, _)) => show,
                Some(_) => true,
                None => false,
            };

            if visible {
                format!("{}.{key}", s.instance)
            } else {
                String::new()
            }
        });

        self.inputs = self.layout.names(
            columns,
            if witness {
                8
            } else {
                4
            },
        );

        if self.experiment {
            self.outputs = self.layout.names(
                s.records.iter().map(|(key, _, _)| key.clone()),
                if cases > 1 {
                    6
                } else {
                    4
                },
            );
        }

        if show {
            self.conditions(out, v)?;
        }

        Ok(())
    }

    fn conditions(&self, out: &mut impl Write, v: &View<'_>) -> Result<()> {
        let mut changed = false;

        for (i, (id, ty)) in v.model.ports.values().enumerate() {
            if let Some((Producer::Intervention { baseline, treatment }, site)) = v.study.producers.get(id) {
                if !changed {
                    self.section(out, L::Intervention)?;
                    changed = true;
                }

                let a = display(cell(*baseline, *site)?, Some(ty), self.locale);
                let b = display(cell(*treatment, *site)?, Some(ty), self.locale);

                write!(out, "    ")?;

                self.inputs.field(
                    out,
                    self.layout,
                    4,
                    i,
                    a.width() + 3 + b.width(),
                    self.layout.paint.change(&a, &b),
                )?;
            }
        }

        let mut fixed = false;

        for (i, (id, ty)) in v.model.ports.values().enumerate() {
            if !self.inputs.labels[i].is_empty()
                && let Some((producer, site)) = v.study.producers.get(id)
                && let Some(x) = producer.resolved_value()
            {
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

                let x = display(cell(*x, *site)?, Some(ty), self.locale);

                write!(out, "    ")?;

                self.inputs
                    .field(out, self.layout, 4, i, x.width(), self.layout.paint.value(&x))?;
            }
        }

        Ok(())
    }

    pub(super) fn bindings(&self, out: &mut impl Write, v: &View<'_>, inputs: &Inputs, all: bool) -> Result<()> {
        let indent = if v.study.request == Request::Supports {
            8
        } else {
            4
        };

        for (i, (id, ty)) in v.model.ports.values().enumerate() {
            if !all
                && !matches!(
                    v.study.producers.get(id),
                    Some((Producer::Set(_) | Producer::Interval { .. }, _))
                )
            {
                continue;
            }

            if let Some(x) = inputs.get(id) {
                let x = display(*x, Some(ty), self.locale);

                write!(out, "{:indent$}", "")?;

                self.inputs
                    .field(out, self.layout, indent, i, x.width(), self.layout.paint.value(&x))?;
            }
        }

        Ok(())
    }
}
