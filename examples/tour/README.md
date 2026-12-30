# Ten things you can do with Millrace

Each study starts with a question. Pick one and run its command from the
repository root after [installing the CLI](../README.md#run-the-examples).
All measurements and assumptions here are synthetic.

If you're used to reading programs from top to bottom, try
[the traffic study](#3-can-a-new-road-slow-everyone-down) first.
Read the claim at the bottom of the file, then follow the names back to
the equations at the top. A `model` describes relationships. An `expt`,
`query` or `hyp` specifies what to investigate. Inside a block-bodied
`func`, statements run in order, as you'll see in the sensor search.

| Research task | Start here |
| --- | --- |
| Simulate individual decisions | [EV charging](charging.mr) |
| Derive a sufficient condition | [Energy storage](storage.mr) |
| Find a counterexample | [Traffic](traffic.mr) |
| Estimate an unobserved parameter | [Thermal conductivity](conductivity.mr) |
| Propagate correlated errors | [Satellite ranging](satellite.mr) |
| Design an experiment | [Sensor placement](sensors.mr) |
| Calculate rare-event risk | [Power outages](outage.mr) |
| Replay an alternative decision | [Inventory](inventory.mr) |
| Test a model simplification | [Climate](climate.mr) |
| Discover and challenge a prediction | [Manufacturing](factory.mr) |

## 1. When will a thousand electric cars charge?

[Charging](charging.mr) gives each household a daily choice. Start at
18:00 with probability 0.6 or wait five hours. A substation receives
the individual start events over two routes.

```sh
millrace simulate examples/tour/charging.mr --for "1 day"
```

With seed 41, 618 drivers charge in the evening and 382 at night.
At 7 kW each for one hour, the two loads are 4,326 and 2,674 kW.
With 4 MW of spare capacity, the evening load exceeds it by 326 kW. Try another
`--seed` or run for `"7 days"` with `-o charging-week` to save the daily
counts. Each household charges once per day. Prices and congestion
have no influence on these independent choices.

**Break it.** Set the probability to 1.6. `millrace check` points to the
invalid probability with `MR-B007`.

## 2. How much energy gets an island through a wind lull?

[Storage](storage.mr) supplies a constant 6 MW deficit for 12 hours.
Only 80% of stored energy reaches the grid. Leave the initial charge
unbound and ask for the condition that makes the final margin nonnegative.

```sh
millrace study examples/tour/storage.mr Reserve
```

The solution is `stored >= 90` MWh. At exactly 90 MWh the grid receives
72 MWh. This assumes sufficient discharge power throughout the lull.

**Break it.** Remove `lull_hours *` from the margin calculation.
`MR-B004` catches the subtraction of power from energy. Alternatively,
keep the model valid and run with `--steps 1`. The open obligation
`MR-O001` tells you the proof budget ran out.

## 3. Can a new road slow everyone down?

[Traffic](traffic.mr) models two routes. Each has a 45-minute leg
and a leg taking one minute per hundred drivers. Initially traffic splits
evenly. A free shortcut connects the two variable legs. Each costs less
than 45 minutes even at full load, so every driver prefers the shortcut.

```sh
millrace study examples/tour/traffic.mr AddingCapacityNeverHurts
```

At 4,000 drivers the original trip takes 45 + 20 = 65 minutes. The
shortcut takes 40 + 40 = 80. That one case refutes the claim within
the model. The route choices follow the specified equilibrium assumptions.

**Break it.** Add `bind road.shortcut = true;` above the intervention.
`MR-C008` rejects the conflicting instructions. A counterexample on its
own is a successful study.

## 4. Can four measurements identify thermal conductivity?

For a uniform slab at steady state the measured temperature drop equals
an instrument offset plus heat flux times thickness divided by conductivity.
[Slab](conductivity.mr) fits both the offset and the reciprocal conductivity
by least squares. The first design column is all ones. The second contains
flux times thickness in W/m. Drops are in kelvin.

```sh
millrace run examples/tour/conductivity.mr Slab 'design=[[1,0],[1,2],[1,4],[1,6]]' 'temperature_drop=[1,2,3,4]' --evidence
```

The fitted offset is 1 K and conductivity is 2 W/(m K). The two columns
are independent and the squared residual is zero. Try perturbing a reading.

**Break it.** Make all four design rows `[1,1]`. The solver can still
return a fit. The rank warning `MR-W003` explains why those measurements
cannot distinguish the offset from the slope. A nonpositive fitted slope
violates the physical requirement for the conductivity output.

## 5. Which measurement errors cancel?

[Satellite ranging](satellite.mr) gives two opposing range measurements
the same clock error, with standard deviation 4 m. Each also has independent
noise with standard deviation 3 m. Inspect both a realization and the
probability law of two projections of the same model.

```sh
millrace run examples/tour/satellite.mr Position
```

Taking half the difference cancels the shared error. The remaining variance
is (9 + 9) / 4 = 4.5 m². Half the sum retains the clock contribution and
has variance 20.5 m². This describes one position coordinate.

**Break it.** Replace `east - west` with `exp(east) - west`. The normal
interpretation has no handler for that operation. `MR-B018` prevents
an unsupported normality claim.

## 6. Where should we put two thermometers?

[Sensors](sensors.mr) considers seven sites on a bar and two possible heat
sources. Subtracting readings removes a common offset. For each affordable
pair, score the squared difference between the two predicted contrasts
divided by the sum of independent noise variances.

```sh
millrace run examples/tour/sensors.mr Design budget=4
millrace run examples/tour/sensors.mr Design budget=6
```

The search considers all 21 pairs. Four credits buy sites 0 and 5
(the mirror image ties and the first pair wins). Six buy 1 and 5.
The score rises from about 98.38 to 177.16. This optimum depends on
the two proposed locations and the assumed response curve.

**Break it.** Supply `budget=1`. No pair is affordable. The function's
precondition fails with `MR-R004` before the search can return a layout.

## 7. How often do both feeders fail?

[Outage](outage.mr) conditions on the weather. Within each weather
state the two initial trips are independent. If just one trips, the
other may trip under the extra load. Each weather state has four initial
outcomes, few enough to enumerate exactly.

```sh
millrace run examples/tour/outage.mr Winter storm=0.01
```

For initial trip probability p and cascade probability c, check the
conditional risk by hand using p² + 2p(1 − p)c. Mixing the weather
states gives about 43.41 outages per million periods. Disabling cascades
gives about 4.01. Exact enumeration removes sampling error. The input
probabilities remain assumptions.

**Break it.** Supply `storm=1.1`. The model rejects the mixture weight
with `MR-R004` when binding the parameter.

## 8. Would ordering earlier have prevented a shortage?

[Inventory](inventory.mr) uses a [two-day demand feed](data/orders.csv).
Monday's decision uses 13 units of demand, leaving 7 in stock. A correction
to 16 arrives after the decision. Both policies use the same information
available at each decision and face the same Tuesday demand of 12.

```sh
millrace study examples/tour/inventory.mr ReorderEarlier
```

With a threshold of 5 the shop misses five sales. Raising it to 8 brings
ten units overnight, avoids the shortage and leaves five units. The model
tracks reported stock and assumes orders arrive in full. It says nothing
about whether the extra stock is worth its carrying cost.

**Break it.** Replace `remaining <= threshold` with `remaining <= 5`.
The warning `MR-W001` points out that the policy change can no longer
reach the recorded outcomes. Try requesting Monday's observation before
publication to see why a required lookup can also fail at preparation.

## 9. Does a simpler climate model change the decision?

[Climate](climate.mr) advances a surface temperature and a deep ocean
temperature in yearly steps under constant forcing in W/m². Setting
heat exchange to zero isolates the surface. Compare the temperature
error and the decision about reaching a threshold separately.

```sh
millrace run examples/tour/climate.mr Approximation horizon=20 forcing=3.7 tolerance=0.1 limit=2.5
```

After 20 steps the coupled surface warms by about 2.00 K and the isolated
surface by 2.96 K. At a 2.5 K limit they disagree. At 3 K the decisions
agree even though the error still exceeds 0.1 K. These are illustrative
energy balances with an annual Euler step, without calibration or a
time-step convergence study.

**Break it.** Remove `mut` from `surface`. The compiler rejects the
update with `MR-B010`. Here the order of statements matters. Both
heat flows must use the temperatures at the beginning of the step.

## 10. Can a faster line ship fewer units?

[Assembly](factory.mr) packs ten units per interval. At mid-shift,
exceeding the buffer forces the line to spend the remaining four intervals
clearing the queue. The [research job](factory.json) specifies the search
domain, evidence, split and testing budget.

```sh
millrace research examples/tour/factory.mr
```

The search finds that speeds of 12 and above miss the target. At 11 the
queue reaches four and 80 units ship. At 12 the queue reaches eight and
only 40 ship. The rule holds for every tested integer speed from 8 to 16.
Slower speeds outside that domain could also miss the target.

The rule predicts 15 of 16 held-out shifts correctly. At decision 26 the
observed shift contradicts it. After accounting for the 18 candidates,
the evidence is insufficient to establish improvement over the baseline.
These hand-built observations exercise the workflow. They provide no
evidence about an actual factory.

**Break it.** Change the default packing capacity to zero. `MR-C005`
rejects the violated premise before the search.

## Run the checks

```sh
cargo test --locked -p millrace-cli --test tour
```

The [result tests](../../crates/millrace-cli/tests/tour.rs) exercise
the public CLI. The [diagnostic tests](../../crates/millrace-cli/tests/tour/diagnostics.rs)
change temporary copies of the sources or supply bad inputs. They verify
the exit status, diagnostic code, severity, message and location.
Source errors can be checked without opening the CSV. Checks on physical
columns, publication times, supplied values and live state run when
that information becomes available.
