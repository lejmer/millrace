# North · A corrected close and a historical fit

All prices in this example are synthetic. One unit of North trades in
SEK. The clock uses whole elapsed seconds from an artificial origin.
Run these commands from the repository root with the built CLI on PATH
or replace `millrace` with `cargo run --locked -p millrace-cli --`.

```sh
millrace check examples/north/north.mr
millrace study examples/north/north.mr Valuation
millrace study examples/north/north.mr Valuation --estimate forecast.history.price -o before
millrace study examples/north/north.mr Valuation --estimate forecast.history.price --as-of 1036801 -o after --output-format csv
```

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
