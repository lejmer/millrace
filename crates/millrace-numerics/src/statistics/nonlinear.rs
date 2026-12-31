//! Small, bounded nonlinear least squares with a streaming QR update.
//! Each evaluation supplies the residual and its physical derivatives.
//! The caller owns the sample, its weights and the model's parameter order.
use super::{Failure, check};

pub mod dynamic;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub lower: f64,
    pub upper: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings<const N: usize> {
    pub bounds: [Bounds; N],
    /// Tolerance on the projected gradient in box coordinates.
    pub tolerance: f64,
    /// Maximum number of complete residual and Jacobian evaluations.
    pub evaluations: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Active {
    Lower,
    Upper,
    Interior,
}

#[derive(Clone, Debug)]
pub struct Fit<const N: usize> {
    pub parameters: [f64; N],
    pub active: [Active; N],
    pub evaluations: usize,
    pub sum_squares: f64,
    pub projected_gradient: f64,
    /// Frobenius condition estimate of the box-scaled Jacobian.
    pub condition: f64,
    /// Inverse information for independent residuals normalized by
    /// known standard deviations. Omitted on the boundary.
    pub inverse_information: Option<[[f64; N]; N]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Rejected {
    pub failure: Failure,
    pub evaluations: usize,
}

impl<const N: usize> Settings<N> {
    pub fn fit(
        self,
        initial: [f64; N],
        rows: usize,
        mut residual: impl FnMut(&[f64; N], usize) -> Result<(f64, [f64; N]), Failure>,
    ) -> Result<Fit<N>, Rejected> {
        let search = dynamic::Search {
            bounds: self.bounds.to_vec(),
            starts: Vec::new(),
            tolerance: self.tolerance,
            evaluations: self.evaluations,
        };

        let result = search.fit(&initial, rows, &mut |point, i, gradient| {
            let (value, g) = residual(point.try_into().expect("fixed parameter dimension"), i)?;

            gradient.copy_from_slice(&g);

            Ok(value)
        })?;

        Ok(Fit {
            parameters: std::array::from_fn(|i| result.parameters[i]),
            active: std::array::from_fn(|i| result.active[i]),
            evaluations: result.evaluations,
            sum_squares: result.sum_squares,
            projected_gradient: result.projected_gradient,
            condition: result.condition,
            inverse_information: result
                .inverse_information
                .map(|matrix| std::array::from_fn(|i| std::array::from_fn(|j| matrix[i][j]))),
        })
    }
}
