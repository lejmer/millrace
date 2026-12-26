//! Candidate conjuncts over finite, typed axes. A proof identifies a
//! sufficient region of the Cartesian product, never an extrapolation.
use crate::{
    discovery::Threshold,
    supports::{Partition, Search},
};
use millrace_core::InputId;
use millrace_symbols::{Domain, Type};

#[derive(Debug, Clone)]
pub struct Axis {
    pub input: InputId,
    /// Storage-unit values in the declared input type.
    pub ty: Type,
    pub levels: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub axis: usize,
    pub threshold: Threshold,
}

pub struct Grid {
    axes: Vec<Axis>,
    cuts: Vec<Cut>,
    rows: usize,
}

impl Grid {
    /// Bound both VM work and the number of Boolean evaluations before
    /// building a truth table. A singleton axis fixes a model input.
    pub fn new(axes: Vec<Axis>, max_rows: usize, max_tests: usize) -> Option<Self> {
        let mut rows = 1usize;
        let mut width = 0usize;
        let mut ids = std::collections::BTreeSet::new();

        for a in &axes {
            if !ids.insert(a.input)
                || !matches!(a.ty, Type::Number(Domain::Int, _))
                || a.levels.is_empty()
                || a.levels.windows(2).any(|p| p[0] >= p[1])
            {
                return None;
            }

            rows = rows.checked_mul(a.levels.len())?;
            width = width.checked_add((a.levels.len() - 1).checked_mul(2)?)?;
        }

        if width == 0 || rows > max_rows || rows.checked_mul(width)? > max_tests {
            return None;
        }

        let mut cuts = Vec::with_capacity(width);

        for (axis, a) in axes.iter().enumerate() {
            for &cut in &a.levels[1..] {
                for high in [true, false] {
                    cuts.push(Cut { axis, threshold: Threshold { cut, high } });
                }
            }
        }

        Some(Self { axes, cuts, rows })
    }

    pub fn axes(&self) -> &[Axis] {
        &self.axes
    }

    pub fn cuts(&self) -> &[Cut] {
        &self.cuts
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Last axis varies fastest. Reconstruct arbitrary witness rows with
    /// one reusable scratch slice.
    pub fn point(&self, mut row: usize, values: &mut [i64]) {
        assert!(row < self.rows && values.len() == self.axes.len());

        for (axis, value) in self.axes.iter().zip(values).rev() {
            *value = axis.levels[row % axis.levels.len()];
            row /= axis.levels.len();
        }
    }

    pub fn search<E>(&self, mut evaluate: impl FnMut(&[i64]) -> Result<bool, E>) -> Result<Search, E> {
        let mut table = Partition::new(self.cuts.len());
        let mut values = vec![0; self.axes.len()];

        for i in 0..self.rows {
            self.point(i, &mut values);

            let outcome = evaluate(&values)?;

            table.push(outcome, |j| {
                let cut = self.cuts[j];

                Ok::<_, E>(cut.threshold.predict(values[cut.axis]))
            })?;
        }

        Ok(Search::new(table))
    }
}
