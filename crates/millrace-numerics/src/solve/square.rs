//! Exact PLU with partial pivoting for square systems. A singular pivot
//! hands the original matrix back to the minimum-norm solver.
use super::{Checked, Q, SolveBudget, limit};
use num_traits::{One, Signed, Zero};

#[derive(Debug)]
pub(super) struct Lu {
    // Row major. Lower diagonal is implicitly one.
    lu: Vec<Q>,
    order: Vec<usize>,
}

impl Lu {
    pub(super) fn factor(columns: &[Q], n: usize, b: SolveBudget) -> Checked<Option<Self>> {
        let mut lu: Vec<_> = (0..columns.len()).map(|i| columns[i % n * n + i / n].clone()).collect();
        let mut order: Vec<_> = (0..n).collect();

        for j in 0..n {
            let mut pivot = j;

            for k in j + 1..n {
                if !lu[k * n + j].is_zero() && lu[k * n + j].abs() > lu[pivot * n + j].abs() {
                    pivot = k
                }
            }

            if lu[pivot * n + j].is_zero() {
                return Ok(None);
            }

            if j != pivot {
                order.swap(j, pivot);

                for k in 0..n {
                    lu.swap(j * n + k, pivot * n + k)
                }
            }

            let (top, rest) = lu.split_at_mut((j + 1) * n);

            let row = &top[j * n..];

            for target in rest.chunks_exact_mut(n) {
                if target[j].is_zero() {
                    continue;
                }

                target[j] /= &row[j];
                limit(&target[j], b)?;

                for k in j + 1..n {
                    if !row[k].is_zero() {
                        let change = &target[j] * &row[k];

                        target[k] -= change;
                        limit(&target[k], b)?;
                    }
                }
            }
        }

        Ok(Some(Self { lu, order }))
    }

    /// Bound every row of the inverse in 1-norm by applying the triangle
    /// inequality to forward and backward substitution with |Pb| <= 1.
    /// The sum of their squares bounds the squared Frobenius norm.
    pub(super) fn bound(&self, b: SolveBudget) -> Checked<Q> {
        let mut v = vec![Q::one(); self.order.len()];

        self.substitute(&mut v, true, b)?;

        Ok(super::norm(&v))
    }

    pub(super) fn solve(&self, rhs: &[Q], out: &mut [Q], b: SolveBudget) -> Checked<()> {
        for (x, &k) in out.iter_mut().zip(&self.order) {
            x.clone_from(&rhs[k])
        }

        self.substitute(out, false, b)
    }

    fn substitute(&self, v: &mut [Q], bound: bool, b: SolveBudget) -> Checked<()> {
        let n = v.len();

        let update = |x: &mut Q, a: &Q, y: &Q| {
            if !a.is_zero() && !y.is_zero() {
                if bound {
                    *x += a.abs() * y
                } else {
                    *x -= a * y
                }
            }
        };

        for i in 0..n {
            let (prev, tail) = v.split_at_mut(i);

            for (a, y) in self.lu[i * n..].iter().zip(prev) {
                update(&mut tail[0], a, y)
            }

            limit(&tail[0], b)?;
        }

        for i in (0..n).rev() {
            let row = &self.lu[i * n + i..];

            let (x, next) = v[i..].split_first_mut().unwrap();

            for (a, y) in row[1..].iter().zip(next) {
                update(x, a, y)
            }

            *x /= &row[0];

            if bound && x.is_negative() {
                *x = -std::mem::take(x)
            }

            limit(x, b)?;
        }

        Ok(())
    }
}
