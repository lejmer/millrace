//! Fit authored pricing representations to an authorised surface. The
//! solver owns no financial formula and receives only training rows.
use super::{Event, Failure, Market, Quote, Rejection, Residual, Side, Surface};
use millrace_base::Cancellation;
use millrace_execution_ir::kernel_math::Kernel;
use millrace_numerics::statistics::nonlinear::{
    Rejected,
    dynamic::{Search, Solution},
};
use millrace_vm::kernel_math::Evaluator;

pub struct Model {
    pub name: String,
    pub path_name: String,
    pub density_name: String,
    pub discount_name: String,
    pub density: Kernel,
    pub discount: Kernel,
    pub search: Search,
    pub expectation: Kernel,
    pub realization: Kernel,
}

pub struct Comparison {
    pub event: Event,
    pub residual: String,
    pub models: Vec<Evaluation>,
}

pub struct Evaluation {
    pub model: Model,
    pub trials: Vec<Trial>,
    pub selected: Option<usize>,
    pub training: Vec<Residual>,
    pub validation: Vec<Residual>,
}

impl Evaluation {
    pub fn best(&self) -> Option<&Solution> {
        self.trials.get(self.selected?)?.outcome.as_ref().ok()
    }
}

pub struct Trial {
    pub initial: Vec<f64>,
    pub outcome: Result<Solution, Rejected>,
}

/// Parameter prefix followed by PricingInputs in the pinned catalogue
/// order. The three extra path coordinates are u, z and the rate shock.
pub struct Inputs {
    values: Vec<f64>,
    end: usize,
}

impl Inputs {
    pub fn new(
        parameters: &[f64],
        market: Market,
        event: Event,
        quote: Quote,
        rate_deviation: f64,
    ) -> Result<Self, Failure> {
        let n = parameters.len();

        if n == 0 {
            return Err(Failure::InvalidSettings);
        }

        let mut inputs = Self::scratch(n);

        inputs.bind(parameters, market, event, quote, rate_deviation);

        Ok(inputs)
    }

    fn scratch(n: usize) -> Self {
        Self { values: vec![0.; n + 12], end: n + 9 }
    }

    fn bind(&mut self, parameters: &[f64], market: Market, event: Event, quote: Quote, rate_deviation: f64) {
        let n = parameters.len();
        let values = &mut self.values;
        let end = self.end;
        let c = quote.contract;

        values[..n].copy_from_slice(parameters);

        values[n..end].copy_from_slice(&[
            market.spot,
            c.strike,
            if c.side == Side::Call {
                1.
            } else {
                -1.
            },
            c.years,
            quote.rate,
            market.yield_rate,
            event.years,
            event.probability,
            rate_deviation,
        ]);
    }

    pub fn coordinates(&self) -> &[f64] {
        &self.values[..self.end]
    }

    pub fn path(&mut self, innovations: [f64; 3]) -> &[f64] {
        self.values[self.end..self.end + 3].copy_from_slice(&innovations);

        &self.values[..self.end + 3]
    }
}

impl Surface {
    pub fn compare_authored(
        self,
        withheld: &[u64],
        event: Event,
        models: Vec<Model>,
        objective: (&str, &Kernel),
        stop: &dyn Cancellation,
    ) -> Result<Comparison, Rejection> {
        if models.is_empty()
            || objective.1.inputs() != 3
            || !(event.years > 0. && event.years.is_finite() && event.probability > 0. && event.probability < 1.)
        {
            return Err(Rejection::Incompatible);
        }

        objective.1.check_derivative(1).map_err(Rejection::Kernel)?;

        let (training, validation) = self.split(withheld, stop)?;

        let market = training.identity().market;
        let mut results = Vec::with_capacity(models.len());
        let mut loss = Evaluator::new(objective.1);

        for model in models {
            let search = &model.search;
            let n = search.bounds.len();

            if n == 0
                || search.starts.is_empty()
                || model.expectation.inputs() != n + 9
                || [&model.realization, &model.density, &model.discount]
                    .iter()
                    .any(|k| k.inputs() != n + 12)
                || results.iter().any(|e: &Evaluation| e.model.name == model.name)
            {
                return Err(Rejection::Incompatible);
            }

            model.expectation.check_derivative(n).map_err(Rejection::Kernel)?;

            let mut inputs = Inputs::scratch(n);
            let mut prices = Evaluator::new(&model.expectation);
            let mut selected = None;
            let mut least = f64::INFINITY;
            let mut trials = Vec::with_capacity(search.starts.len());

            for initial in &search.starts {
                let mut fault = None;

                let mut reject = |e| {
                    fault = Some(e);

                    Failure::Resolution
                };

                let outcome = search.fit(initial, training.quotes.len(), &mut |p, i, g| {
                    if stop.cancelled() {
                        return Err(Failure::Cancelled);
                    }

                    let q = training.quotes[i];

                    inputs.bind(p, market, event, q, 0.);

                    let price = prices.vjp(inputs.coordinates(), 1., g).map_err(&mut reject)?;
                    let mut slope = [0.; 1];

                    let error = loss
                        .vjp(&[price, q.midpoint(), q.half_spread()], 1., &mut slope)
                        .map_err(&mut reject)?;

                    for v in g {
                        *v *= slope[0]
                    }

                    Ok(error)
                });

                if let Some(error) = fault {
                    return Err(Rejection::Kernel(error));
                }

                if let Err(e) = outcome
                    && e.failure == Failure::Cancelled
                {
                    return Err(Rejection::Solver(e));
                }

                if let Ok(ref solution) = outcome
                    && solution.sum_squares < least
                {
                    least = solution.sum_squares;
                    selected = Some(trials.len());
                }

                trials.push(Trial { initial: initial.clone(), outcome });
            }

            let mut result = Evaluation {
                model,
                trials,
                selected,
                training: vec![],
                validation: vec![],
            };

            if let Some(best) = result.best() {
                let mut evaluator = Evaluator::new(&result.model.expectation);

                let mut gradient = vec![0.; n];

                let mut score = |data: &Surface| {
                    data.quotes()
                        .iter()
                        .map(|&quote| {
                            if stop.cancelled() {
                                return Err(Rejection::Score(Failure::Cancelled));
                            }

                            inputs.bind(&best.parameters, market, event, quote, 0.);

                            let g = gradient.as_mut_slice();
                            let price = evaluator.vjp(inputs.coordinates(), 1., g).map_err(Rejection::Kernel)?;

                            Residual::new(quote, price, g, best.inverse_information.as_deref())
                                .map_err(Rejection::Score)
                        })
                        .collect::<Result<Vec<_>, _>>()
                };

                let train = score(&training)?;
                let valid = score(&validation)?;

                result.training = train;
                result.validation = valid;
            }

            results.push(result)
        }

        Ok(Comparison {
            event,
            residual: objective.0.into(),
            models: results,
        })
    }
}
