# Solve a numerical problem

Build once from the repository root with `cargo build --locked --release -p millrace-cli`.
Use the binary in `target/release` for the following commands.

```sh
millrace eval examples/numerics/methods.mr fit --solve
millrace eval examples/numerics/methods.mr density --solve -o density
millrace eval examples/numerics/methods.mr heat --solve --format json
```

[methods.mr](methods.mr) imports [std.numerics](../../stdlib/std/numerics.mr).
Each constant describes a calculation. Replace the name after the file to
choose a different one. Keep the same driver when changing the functions.

| Constant | What to check |
| --- | --- |
| `area` | Integral of xÂ² from zero to one is 1/3 |
| `zero` | Positive root of xÂ² âˆ’ 2 is about 1.414214 |
| `minimum` | Quadratic loss reaches zero at 1.25 |
| `slope` | xÂ² at 3 has value 9 and derivative 6 |
| `density` | The first sample of the standard normal density is about 0.39894228. The grid repeats after one Fourier period |
| `heat` | Curvature and the source cancel. The middle node remains 0.25 |
| `average` | Product of two independent uniform coordinates has expectation 0.25. Assess sampling error across 256 shifts |
| `fit` | The smallest squared mean residual occurs at 1.2. Check `resolved` before using the candidate |

Try changing the list of candidates to `[1.2, 1.2]`. The search reaches its
maximum and returns `resolved = false` because both candidates have the
same residual on every draw. Tightening the verification width also makes
it harder for the result to qualify. The two loss estimates can be negative
because the estimator multiplies independent residuals to remove the noise
variance from the objective.

See the [numerical rules](../../docs/language/numerics.md) for units, bounds,
diagnostics and error interpretation. [North](../north/README.md) shows
how to fit prices analytically and check them against simulated payoffs.

## Fit a volatility with noisy payoffs

```sh
millrace eval examples/numerics/volatility.mr raw_fit --solve
millrace eval examples/numerics/volatility.mr reduced --solve
```

[volatility.mr](volatility.mr) prices a one-year call with spot and strike
both 100, zero rates and no dividends. The synthetic quote comes from
the closed form at volatility 0.20. Both fits compare the same three
volatilities, with identical seeds, verification budget and stopping rules.

For a standard normal Z, let P = max(Z, 0). Its mean is 1/√(2π).
Symmetry gives E[P²] = Pr(Z > 0) = 1/2. Subtracting these two centred
terms with the factors shown in the source preserves the expected payoff
at **every** candidate. They approximate the first two orders of the
positive lognormal return. They are specific to this payoff and proposal.

| Seed 42 | Training units | Verification units | Evaluations | Verification loss standard error | Resolved |
| --- | ---: | ---: | ---: | ---: | --- |
| Plain | 8,192 | 1,024 | 55,296 | 5.613 | No |
| With controls | 32 | 1,024 | 6,336 | 0.00305 | Yes, 0.20 |

Both report 0.20. Only the second result met the accuracy requirements.
This comparison counts payoff evaluations. The controlled function does
more arithmetic per evaluation. The example uses a known answer to check
the estimator. For ordinary vanilla calibration with a usable formula,
use the analytic method as in North.
