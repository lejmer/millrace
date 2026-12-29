# North · A corrected close and a historical fit

All prices in this example are synthetic. One unit of North trades in
SEK. The clock uses whole elapsed seconds from an artificial origin.
Run these commands from the repository root with the built CLI on PATH
or replace `millrace` with `cargo run --locked -p millrace-cli --`.

```sh
millrace check examples/north/north.mr
millrace inspect examples/north/north.mr Valuation -v
millrace study examples/north/north.mr Valuation
millrace study examples/north/north.mr Valuation --estimate forecast.history.price -o before
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --as-of 1036801 -o after --output-format csv
```

Inspection resolves the study without opening any feed. Check the
mapped physical fields, the currency per instrument, the half-open
training and scoring windows, and the valuation cutoff. With `-v`,
follow `closes.price` to its column mapping in [markets.mr](markets.mr)
and `surface.chain` to its training interval in [north.mr](north.mr).
Use `--format json` for full unit identities, scales and source ranges,
or `-o plan` for the `observation_plan` table. Declared inputs include
sources for optional fits. Inspection cannot establish the number of
matching records or whether the files are readable.

[Contracts](contracts.mr) supply the two nominal units.
[Markets](markets.mr) describes the rows and the mapping to exchange
columns. The [payoff](payoffs.mr) has no dependency on a provider or
vintage. The [experiment](north.mr) specifies those choices. Its
exercise value at the decision time is 4.50 SEK per unit. That value is
intrinsic and has no option time premium.

Open `before/members.parquet` and `after/members.csv`. The last training
close occurred at tick 950400. The original observation was published
one second later at 104.50. The exchange corrected it to 101.00 just
after the decision. Sequence 10 is the same observation in both runs.
Revision 1 replaces revision 0. No extra return appears. The exact
coefficients 10450 and 10100 are in öre. The manifest includes the
declared price type and scale.

The estimated mean log return per second equals
`ln(final / 100) / 950400`. There are nine increments over eleven
days. One spans the weekend. Each standardized innovation accounts for
its actual elapsed interval. See `estimates`, `covariance` and
`innovations` in each output directory.

`--as-of` changes the information available to estimation alone.
The sample's economic window stays fixed. Trying
`--estimate forecast.future.price` fails even if the cutoff extends
past the holdout. This small sample illustrates revision handling.
Its estimated drift is too uncertain to justify a trading decision.

## Fit the pricing law and inspect a miss

```sh
millrace study examples/north/north.mr Valuation --calibrate surface.chain -o comparison
millrace study examples/north/north.mr Valuation --calibrate surface.chain --paths 32768 --seed 19 --format json
```

Start with [processes.mr](processes.mr). Each `ValuationSpec` in
`EuropeanTerms.valuation_specs` pairs an expectation with an independently
evaluated path, a density ratio and a discount function. Each record also
supplies bounds and starting points for the fit. The JSON report lists the
fitted candidates under `models`.

Here the proposal already samples the pricing law, so the ratio is one.
The path calls the [payoff](payoffs.mr) at maturity. The analytic leg
calls [black](../../stdlib/std/finance/pricing.mr) for each conditional
branch. Only the analytic leg enters the fit. Changing
`--paths` changes the simulation cost and precision alone.

To try a different representation, add a `ValuationSpec` with a unique
expectation name. Pass annual variance as its first parameter and use `p[0] * q.years`
as the integrated variance in both functions. Compare the estimate
with the square of the diffusion volatility. The CLI
[test](../../crates/millrace-cli/tests/bundles.rs) runs this experiment
with two starts alongside the three original models.

The `terms` declaration fixes the spot at 104.50, the cash rate at
3%, the dividend yield at 1% and the event probability at 25% under
the cash pricing measure. The annual rates are continuously compounded.
These explicit inputs remain fixed even if you estimate the corrected
history. The fixture contains two expiries, five strikes each. It was
constructed with 18% volatility and a possible switch to 52% after
73 days. Midpoints are rounded to the nearest öre and the half spread
is five öre. The regime process has one possible change at a known date.

Sequences 2 and 9 are withheld before fitting. Every law gets three
starts. The selected start minimizes the sum of squared training errors
in half spreads. Inspect `starts.parquet` for failures and
`parameters.parquet` for active constraints. An attempt can run out
of numerical resolution near the minimum. The tool retains that failure.
A full family with no successful fit leaves its validation open.

The regime fit recovers about 0.17978 and 0.52063. Both withheld
predictions lie inside the spread. Diffusion misses sequence 2.
In `residuals.parquet` that row has a bid of 1390, ask of 1400 and
price of about 1412.27 in öre, roughly 3.45 half spreads above the
midpoint. The jump fit approaches its lower loss bound and misses the
same contract. The terminal table displays monetary differences in SEK
per North. Exported prices use the declared storage units.

`paired.parquet` compares the discounted terminal payoffs of each
alternative and diffusion on the same random draws. Compare their
difference with the difference of the two analytic columns. Changing
the seed changes the simulation alone. Standard errors describe Monte
Carlo noise conditional on the fitted parameters. The inverse information
in the manifest is local curvature under the weighting convention.
An observed spread is not an estimate of measurement variance.
Two synthetic validation instruments cannot establish a predictive
advantage in a real market.

## Score a frozen forecast

```sh
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --score future -o forecast
```

The `schedule` constant fixes three prediction times and their anchor
and outcome dates before looking up any outcomes. The first prediction
uses 104.50, the uncorrected close known at the decision. Scoring uses
the log ratio of 102.25 to that original anchor. Each of the next two
predictions explicitly uses a newly published close as its anchor.
The historical coefficients stay frozen throughout the holdout.

In this fixture the estimated drift loses to predicting no change on
two of three horizons. Its mean squared log-return error is about
0.000531 versus 0.000274. Inspect `forecasts.parquet` and
`scores.parquet` by ordinal. These are descriptive errors. A better
fit to option prices does not establish a better forecast of returns.

## Choose a training window before the holdout

Use the development sample for this comparison. Both schedules forecast
the same three outcomes before the holdout starts.

```sh
millrace study examples/north/north.mr Valuation --estimate development.seed_history.price --score tuning --schedule trailing -o trailing
millrace study examples/north/north.mr Valuation --estimate development.seed_history.price --score tuning --schedule cumulative -o cumulative
```

Join `folds`, `forecasts` and `scores` by ordinal. The trailing fit uses
five closes each time. The expanding fit uses six, eight and nine.
The seven-day fit misses the no-change benchmark three times and the
expanding fit twice. Three synthetic cases cannot establish a reliable
winner. Fix the method before testing `forecast.future`. That final
comparison always freezes the fitted law.

## Reproduce the study offline

Use the same Millrace executable for recording and replay. The synthetic
North fixtures may travel with the study.

```sh
millrace study examples/north/north.mr Valuation --calibrate surface.chain --seed 19 --bundle chain.mrb --embed-inputs
millrace study chain.mrb Valuation -o replay
```

The second command uses the recorded terms, sampling design, seed and
path count. It needs neither the project nor the CSVs. The archive
includes the option file. The unrelated close file stays outside it.
A replay uses virtual source names and preserves the declaration offsets.

For proprietary feeds keep the data local. The default archive records
the code (including literal paths in the source), job and input
fingerprints. It requires explicit permission to read an input directory.

```sh
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --score future --bundle forecast.mrb
millrace study forecast.mrb Valuation --input-root examples/north
```

Try that replay against a **copy** of the input directory. Change one
closing price there and repeat. `MR-D003` identifies the `closes` source
before the forecast starts. Even a change outside the selected window
changes the file fingerprint. Keep a clean copy if you need later replay.

Only replay trusted projects. `--embed-inputs` copies each selected file
in full, including columns and dates outside the query. Review data rights
and the source text before sharing either kind of archive.

## Fit a loss written in Millrace

```sh
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --objective downside
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --objective downside --as-of 1036801
```

The `downside_loss` function gives three times as much weight to a price
below the trial level as to one above it. This estimates the 25% expectile
of the ten closing **levels**, each receiving one observation. Uneven time
intervals matter for the log-return model. They receive no extra weight
in this different question.

Prices are divided by a reference of 100 SEK per unit. Multiply the
estimated ratio by 100 for the corresponding level. An independent
check sorts the ten prices and gives the lowest four weight three and
the others weight one. The resulting weighted mean falls between the
fourth and fifth observations in both vintages, so the weights are
consistent with the fitted value. The original level is 100.48 SEK.
After the correction it is 90257/900 SEK. The search bracket is a
numerical tolerance. It gives no sampling confidence interval.

## Generate and independently check a larger project

The checked-in case needs only Millrace. The optional generator uses
Python 3.12 or later and DuckDB (tested with 2.0.1). Pick a new directory.

```sh
python examples/python/north/generate.py north-large --extra-quotes 8192 --extra-strikes 100
millrace study north-large/columnar.mr Valuation --calibrate surface.chain
python examples/python/north/verify.py north-large
```

Omit both counts to reproduce the original CSV records and get equivalent
Parquet inputs. The generator records the seed, DuckDB version and input
hashes in `data/generation.json`. It computes the chain independently with
the complementary error function. Added strikes keep the original two
holdouts. The verifier compares both encodings including model selection,
forecast errors and paired estimates. It recomputes drift and variance from
the CSV using only revisions available at each cutoff.

The larger command produced 73,738 historical records with seed 271828.
Each extra path starts at a visible close and runs for less than a day.
The next fixture close resets the level. This exercises import, sorting
and fitting. Those resets invalidate any claim of recovering the generating
volatility from this combined history.

## Map a vendor feed

| Input | Preparation and units |
| --- | --- |
| Trades or closes | Select one instrument, venue and currency. Map economic time and actual first receipt separately. Keep every revision under the same event and sequence. Convert prices exactly to SEK per unit at scale two or declare a finer scale. |
| Option chain | Use a synchronized slice at the decision, one sequence per contract. Supply European style, side, strike, absolute expiry tick and bid and ask per underlying unit. Normalize lot sizes and premiums and keep quotes at their actual availability. Exclude stale or crossed quotes under a documented policy. |
| Rates | Use discount factors observable at the decision in the settlement currency. The constant-rate control uses continuous annual rates on elapsed 365-day years. A single flat rate only describes a flat curve. |
| Dividends | The example assumes a continuous annual yield. Record the source and vintage of that assumption. Cash dividends require an explicit ex-date, payment date and amount model. |
| Corporate actions | Preserve instrument identity through renames. Apply splits consistently to prices, strikes, deliverables and multipliers using only notices available at each decision. Keep unadjusted values and the notice history for replay. |

Never transfer the artificial origin or the synthetic publication delay to
a real feed. Specify the clock, time zone, holidays and availability policy
at ingestion. Keep licensed files outside the example and use a reference
bundle when redistribution is restricted. See the [historical FX check](../empirical/rates.md)
for a separate public-source example.

## Replace the observed forward path and resume

The exchange also recorded a synthetic interest-rate strip at the
valuation tick. Each row gives the continuously compounded annual rate
in basis points for a half-open interval of absolute ticks. The four
observed forwards are 250, 350, 325 and 275 basis points. The resulting
six-month and one-year zero rates both equal 3%, matching the original
flat control at those expiries. The correction to 300 is still unknown.

```sh
millrace study examples/north/north.mr Valuation --calibrate surface.chain --rates curve.strip
millrace study examples/north/north.mr Valuation --calibrate surface.chain --rates curve.strip --rate-model rate_risk --pause-after 2048 --save part.bin
millrace study examples/north/north.mr Valuation --calibrate surface.chain --rates curve.strip --rate-model rate_risk --resume part.bin -o rate-run
millrace study examples/north/north.mr Valuation --calibrate surface.chain --rates curve.strip --rate-model rate_risk --bundle risk.mrb --embed-inputs
millrace study risk.mrb Valuation
```

The first run fits each equity law on the observed curve and compares
the alternatives with diffusion. The second keeps each fitted equity
law fixed and varies only rates. It stops after 2,048 of the default
8,192 pairs for each contract and law. Only the checkpoint is published.
The third verifies the sources, input snapshots, fitted experiment and
draw addresses before continuing. Use trusted checkpoints. The last
two commands reproduce the completed experiment from scratch offline.

`forwards` gives the selected segment revisions. `residuals.zero_rate`
gives the actual rate used per contract. In the rate comparison,
`paired.control` uses the deterministic forward path and
`paired.alternative` uses an independent Ho–Lee shock of two percentage
points per square-root year. Both imply the same initial bond prices.
The analytic regime difference for sequence 9 is about 0.01232 SEK.
The export expresses prices in öre. Compare the paired standard error
before interpreting small simulated differences.

The [terminal calculation](../../docs/design/research.md#short-rate-sensitivity-of-a-european-price)
integrates short-rate risk exactly for these European payoffs. This is
a sensitivity check at fixed equity parameters. Recalibration under the
stochastic-rate law would answer a different question. Neither run
uses realised future rates.

## Check a claim against both releases

[Process assumptions](processes.mr) supply the event timing, probability
and rate shock independently of the [payoff](payoffs.mr). The experiment
chooses which strikes to withhold. The [hypotheses](hypotheses.mr)
import the same scenario and ask whether the intrinsic value at the
close was at least 4 SEK per unit.

```sh
millrace study examples/north/hypotheses.mr OriginalFloor
millrace study examples/north/hypotheses.mr RevisedFloor --format json
```

The original release supports the bound in the single eligible case.
The revision refutes it with 1 SEK. Inspect
`metadata.inputs.spot.producer.reading` in both JSON reports. Sequence 10
and the economic tick stay fixed. Only the later knowledge cutoff can
select revision 1. This counterexample concerns a recorded close.
It gives no evidence that a trader could have known the correction at
the original decision.

## Check a split and cash distribution

[Adjusted](actions.mr) is a second history over the North closes. The
[mark feed](data/marks.csv) supplies raw prices, cumulative entitlements
and their publication vintage together. Each release is a complete mark.
A trading day here is labelled by elapsed days from the fixture origin.

```sh
millrace study examples/north/actions.mr Adjusted
millrace study examples/north/actions.mr Adjusted --estimate account.history.wealth
millrace study examples/north/actions.mr Adjusted --estimate account.history.wealth --as-of 1036801
```

Start long one share at SEK 200. At day 7 a two-for-one split makes it
two shares. Each trades at 99.27, so the position is worth 198.54.
An original call on one share at strike 200 now delivers two shares at
strike 100 each. At day 9 each share goes ex-dividend for SEK 0.50.
Count the SEK 1 receivable at face value, pay it on day 11 and keep it
as cash. Assume zero tax, default risk and interest on the cash. Payment
changes the form of the asset and adds no second dividend.

The model values the option using raw prices. Its initial intrinsic
value is 2 × (104.50 − 100) = SEK 9 per original contract. The historical
fit uses wealth per original share, including the distribution. For
the two vintages the ending values are 210 and 203. Check the estimated
log drift against `ln(210 / 200) / 950400` and `ln(203 / 200) / 950400`.
The [generator](../python/north/generate.py) supplies the equivalent
Parquet study in `positions.mr`.

For a negative control change the first post-split strike to 200 or
leave cash out of the day 9 wealth. Estimation must reject that row
even though the requested column alone looks like a valid positive price.
The feed must publish the composite no earlier than every contributing
notice. These row checks establish arithmetic consistency. A vendor's
claim about announcement dates still needs independent evidence.

## Separate calibration sensitivity from simulation error

Read `residuals.local_scale` in the calibration output. The JSON summary
gives its maximum over the withheld instruments as
`max_validation_local_scale` for each selected family. The unit is öre.
A value of 3 means the largest local price change is approximately 3 öre
for a perturbation with Euclidean length one in units of training
half-spreads. Only the eight fitting quotes contribute. The withheld
contract contributes its terms. Its midpoint cannot affect this scale.

Use the full inverse information matrix, including the covariance between
regime volatilities. For price gradient **g** and normalized training
Jacobian **J**, the scale is the square root of
`gᵀ (Jᵀ J)⁻¹ g`. This is a linearization around the selected interior
fit. Leave the field empty when the calculation is unavailable, including
an active bound. The test bumps every training midpoint in both
directions, independently refits and compares both validation prices.

Interpreting this scale as a statistical standard error would require
an additional assumption of independent quote errors with standard
deviations equal to their half-spreads. The fixture makes no such claim.
Compare `paired.standard_error` separately. More paths can reduce Monte
Carlo noise without reducing quote sensitivity or disagreement across
families.

## Refit from a published membership table

The [audit module](audit.mr) reads the `members` table of the first fit.
Use the mapping with the one-second clock and integer öre per share in
this example. Check the original manifest for the unit and scale before
using this mapping with another result. A denominator other than one
fails the record contract. Use an empty working directory under `target`
to keep generated data separate from the source project.

```powershell
New-Item -ItemType Directory target/north-replay
Copy-Item examples/north/audit.mr target/north-replay/
millrace study examples/north/north.mr Valuation --estimate forecast.history.price -o target/north-replay/before
millrace study target/north-replay/audit.mr Replay --estimate recorded.history.numerator
```

The two selections have different physical fingerprints. Both have ten
observations and nine increments. Multiplying every close by 100 leaves
all log increments unchanged. Compare the drift and volatility per
square root second in JSON. The exported membership is already selected.
It cannot reveal an omitted correction or recover the original feed.
For a new as-of date, reopen the source or a complete embedded bundle.
