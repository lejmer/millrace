# Two sustained simulations from source

[Run both programs](../../examples/README.md#run-the-integrated-economies) ·
[Selection rules](../design/economies/selection.md) ·
[Controls](../../crates/millrace-frontend/tests/sustained.rs)

## What would disprove the model claim?

Test the claim that tighter credit **always** reduces first-day production.
Take the no-shock control (set `outside.weather.intensity` to `{"Real":0.0}`).
Vary the ceiling from SEK 2 to 1 and settlement from 30 s to three hours.
The four arms start with no firm or household cash, ten firm shares, no bread,
one SEK in the treasury and SEK 50,000 each at bank and dealer. The public
payment and tax each require one available SEK. Prices and wages below use SEK.

| First day | Base | Tight | Slow | Both |
| --- | ---: | ---: | ---: | ---: |
| 06:10:01 share sold, price | 1 | 1 | 1 | 1 |
| 06:10:31 cash at firm | 1 | 1 | 0 | 0 |
| 07:05 loan disbursed | 2 | 0 | 2 | 0 |
| 08:00 wage and output | 3 and 4 | 0 and 0 | 0 and 0 | 0 and 0 |
| 12:00:10 units sold | 4 | 0 | 0 | 0 |
| 15:00 tax paid | 1 | 1 | 1 | 1 |
| 16:00:01 shares bought back | 1 | 0 | 1 | 0 |
| 20:05 principal repaid | 2 | 0 | 1 | 0 |
| 21:00 defaulted principal | 0 | 0 | 1 | 0 |

The settlement instruction differs already at fill. The first different
posting is at 06:10:31. Both firms still ask for two at 07:00. With
slow settlement the cash arrives at 09:10:01, too late to hire.
Tightening alone first changes the lender's decision at 07:05. Both
treatments change the 08:00 hiring decision relative to base. The
household still tries to buy with its benefit, but the pantry is empty.
With slow settlement **already in place**, tightening changes lending
and defaults without changing output. This is a deterministic counterexample.
Outstanding defaulted principal survives midnight until write-off at 01:00.

## Paired study

Run `cargo run --locked --release -p millrace-frontend --example sustained`.
The [driver](../../crates/millrace-frontend/examples/sustained.rs) emits CSV
of 365-day totals in natural counts and minor currency units, using the
same source compiler, VM and stream as the CLI. Pair by replicate. Keep
seed 17, group 0, clocks, endowments and all other policies fixed.
A compound Poisson bulletin arrives at rate 0.00001 per second with
stress probability 0.25. It replaces the prior regime. Firm, dealer
and household learn at delays 0, 300 and 1,800 seconds. Stress halves
shift output and intended demand, and raises the dealer's morning bid.
The alternative household hears news but targets four units regardless
of regime, still subject to the same budget and delivery rules.

Use replicates 0–15 for exploration and 16–31 for evaluation. This is a
synthetic holdout, with no fitting to observations. Compare annual bread
output. Require baseline mean error at most 5% and absolute error in
**each** mean policy contrast at most five units per 100 days (18.25
per year). Compute contrasts within replicate before averaging. Numbers
in parentheses are sample standard deviations across replicates divided
by four, including for paired differences. These are Monte Carlo standard
errors conditional on these assumptions.

| Holdout, 16 pairs | Base | Tight | Slow |
| --- | ---: | ---: | ---: |
| Adaptive output | 1271.50 (7.53) | 11.00 (2.98) | 0 (0) |
| Fixed output | 1193.75 (11.56) | 26.63 (6.68) | 0 (0) |
| Adaptive shifts | 362.94 (0.61) | 4.88 (1.16) | 0 (0) |
| Adaptive defaults | 81.81 (4.23) | 4.19 (0.88) | 274.81 (3.79) |
| Adaptive spending, SEK | 1268.88 (7.61) | 11.00 (2.98) | 0 (0) |
| Adaptive share volume | 716.63 (4.84) | 19.75 (2.32) | 730 (0) |

Exploratory mean adaptive output was 1273, 15.625 and 0. The holdout
adaptive effects were −1260.50 (7.72) and −1271.50 (7.53). Three tight
runs and all slow runs produced nothing. The fixed basket misses the
baseline by −77.75 (4.51), or −6.11%, and shifts the two effects by
+93.375 (5.89) and +77.75 (4.51). **Reject this substitution** for
the declared purpose even though it preserves the interface and agrees
exactly on slow-arm output. Fewer defaults can reflect fewer loans.
Equal output can conceal different exposures. A single worker, standing
labour offer, indivisible shift, fixed wage, fixed goods price, full
write-off and binding funding deadline limit interpretation. These
numbers do not estimate a policy effect in any real economy.

## Long run and session

The ten-year seed-17 base dataset has 65,700 daily cells. 3,628 shifts
issue 12,672 units. Sales consume 12,670. Lending of 538,500 minor units
equals 446,700 repaid plus 91,800 written off. There are 825 defaults and
7,274 settled share trades. Closing prices span SEK 1–2. Never sum
inventory or arrears across closes to recover production or losses.

In the market the retail hazard changes at 09:00, 10:00, 15:30 and
16:00. Rate depends on sampled risk, wealth at the fixed 100 mark and
previous submissions. A low-capital client starts at the threshold.
A fill through the spread can therefore reduce subsequent intensity.
Side, size and participation have independent addressed draws. A dealer
replaces inventory-sensitive quotes every minute. A fund manager and
tactical strategy share one wallet. A 15:55 target may exceed resting
depth. Order handling, fill, immediate settlement and publication
1,000 microseconds later are separate observations.

| Clients | Retail rate per second | Eligible | Participation | Opportunities | Submitted | All prints |
| ---: | ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | 0.000005 | all | .85 | 98 | 85 | 89 |
| 100,000 | 0 | all | .85 | 0 | 0 | 4 |
| 100,000 | 0.000005 | half in expectation | .85 | 4923 | 4194 | 4189 |
| 100,000 | 0.000005 | all | .85 | 9899 | 8379 | 8364 |
| 100,000 | 0.000010 | all | .85 | 19547 | 16577 | 16395 |
| 100,000 | 0.000005 | all | .50 | 10033 | 4974 | 4968 |
| 100,000 | 0.000005 | all | 0 | 10211 | 0 | 4 |

The full baseline has 8,379 accepted retail commands, zero refusals,
three tactical submissions and one rebalance. The trade table independently
gives 8,364 settlements and 18,698 shares at SEK 99.97–100.03. An accepted
immediate-or-cancel command can expire without a fill. Five-minute series
agree on total volume and prints. The zero participation arm retains the
same innovation addresses but suppresses all retail orders. Because
attempts and wealth feed back into the clock, opportunity counts can
change. These are paired paths, not distribution estimates. See also
[short venue and bakery controls](../design/economies/library.md).

## Cost probe

Set `SUSTAINED_COSTS=1` for the same release command (PowerShell
`$env:SUSTAINED_COSTS='1'`). Each row below is one instrumented
Windows x64 sample. Regional allocator deltas exclude stack, OS cache and
archive files. Advance includes streaming to counters and writing the
trade archive. Saving seals it. Restore reopens and validates it. The
probe checks byte-identical reserialization. Compare the earlier
[fixed circulation](circulation.md) and [series density](series.md)
controls separately.

| Years | Sequence | Advance ms | Allocations | Net bytes during advance | Image bytes | Restore ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 20165 | 17.3 | 10286 | 28784 | 1006 | .52 |
| 10 | 201836 | 138.6 | 101796 | 28784 | 1020 | .52 |
| 100 | 2015676 | 1225.5 | 1015772 | 29936 | 1056 | .39 |

At ten years cold/reused compilation took 1.94/1.11 ms, VM preparation
16 µs (12,192 bytes), run preparation 1.99 ms (5,508 bytes), checkpoint
5.43 ms and teardown .18 ms. Archive and cumulative allocation traffic
grow with work. The restart image stays near 1 KiB.

For 100,000 clients, cold/reused compilation took 175/182 ms. Reuse
retained 28,492,711 bytes in a fresh plan, including population data.
VM preparation took 18 µs and 7,056 bytes. Run preparation took 5.64 ms
and 18,402,490 bytes. Simultaneous opening took 312 ms and retained
78,334,012 additional bytes. Remaining execution took 740 ms (54,499
allocations, 7.13 MB allocated, 2.69 MB net released). The 6,033,570
byte image took 26.4 ms to save and 22.8 ms to restore. Teardown took
4.36 ms. With zero retail intensity the rest of the day still took
512 ms including three population-wide pace changes. Audit burst scratch
and allocation traffic before drawing conclusions about sparse costs.

## After review

One more Windows x64 release sample with the same driver, horizons,
observation grid and trade archive. The preceding section records the
pre-fix control. Allocation calls below exclude reallocations, which
are reported separately. Both include scratch warm-up.

| Phase | Allocation calls before → after | Reallocations before → after | Post-fix ms | Post-fix net bytes |
| --- | ---: | ---: | ---: | ---: |
| 1 year | 10,286 → 141 | 31 → 32 | 14.8 | 28,156 |
| 10 years | 101,796 → 141 | 31 → 32 | 149.8 | 28,156 |
| 100 years | 1,015,772 → 141 | 33 → 34 | 1460.9 | 29,308 |
| Market open | 13,358 → 33 | 88 → 104 | 323.7 | 76,297,268 |
| Rest of day | 54,499 → 44 | 12 → 12 | 660.0 | 10,884 |

The one-, ten- and hundred-year images remain 1,006, 1,020 and 1,056
bytes. Restore took 0.61, 0.48 and 0.58 ms. Ten years allocated 28,592
bytes during advance. The number of allocation calls also stayed at 44
after opening across all seven market arms, even at zero participation.
Wide or mixed-unit messages still use the general sequence layout.

For the full market the fixed index reserves 2,097,152 bytes for
131,072 leaves and their tree, even when all retail rates are zero.
The state write log and clock storage are reused. The net VM, run,
opening and subsequent advance allocations together rose from
94,048,970 to 96,814,850 bytes (+2.94%). The retained cost depends on
live layout and the largest batch. It is separate from the plan,
external archive and serialised checkpoint.

Cold/reused compilation took 189/193 ms. VM preparation took 17 µs
and run preparation 8.59 ms. The same 6,033,570 byte checkpoint took
15.85 ms to save and 21.11 ms to restore. Teardown took 3.14 ms.
The measurement supports an allocation reduction. Elapsed times move
in both directions, including a slower ten-year sample, and do not
establish an overall speedup. See the [review](../reviews/m105.md#closure)
for the matched evidence checks.
