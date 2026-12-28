//! Dynamic boundary for records with a runtime parameter count. Choose
//! the fixed-size solver once per start, outside the evaluation loop.
use super::{Active, Bounds, Failure, Rejected, Settings};

#[derive(Debug)]
pub struct Solution {
    pub parameters: Vec<f64>,
    pub active: Vec<Active>,
    pub evaluations: usize,
    pub sum_squares: f64,
    pub projected_gradient: f64,
    pub condition: f64,
    pub inverse_information: Option<Vec<Vec<f64>>>,
}

pub type Residual<'a> = dyn FnMut(&[f64], usize, &mut [f64]) -> Result<f64, Failure> + 'a;

pub struct Search {
    pub bounds: Vec<Bounds>,
    pub starts: Vec<Vec<f64>>,
    pub tolerance: f64,
    pub evaluations: usize,
}

impl Search {
    pub fn fit(&self, initial: &[f64], rows: usize, residual: &mut Residual<'_>) -> Result<Solution, Rejected> {
        macro_rules! dispatch {
            ($($n:literal),*) => {
                match self.bounds.len() {
                    $($n => self.solve::<$n>(initial, rows, residual)),*,
                    _ => Err(Rejected { evaluations: 0, failure: Failure::InvalidSettings }),
                }
            }
        }

        dispatch!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16)
    }

    fn solve<const N: usize>(
        &self,
        initial: &[f64],
        rows: usize,
        residual: &mut Residual<'_>,
    ) -> Result<Solution, Rejected> {
        let invalid = Rejected { evaluations: 0, failure: Failure::InvalidSettings };

        let settings = Settings::<N> {
            bounds: self.bounds.as_slice().try_into().map_err(|_| invalid)?,
            tolerance: self.tolerance,
            evaluations: self.evaluations,
        };

        let result = settings.fit(initial.try_into().map_err(|_| invalid)?, rows, |x, i| {
            let mut g = [f64::NAN; N];
            let y = residual(x, i, &mut g)?;

            Ok((y, g))
        })?;

        Ok(Solution {
            parameters: result.parameters.into(),
            active: result.active.into(),
            evaluations: result.evaluations,
            sum_squares: result.sum_squares,
            projected_gradient: result.projected_gradient,
            condition: result.condition,
            inverse_information: result
                .inverse_information
                .map(|matrix| matrix.into_iter().map(Vec::from).collect()),
        })
    }
}
