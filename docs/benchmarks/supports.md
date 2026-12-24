# M3.2c and M3.2d proof costs

Use the [requirements protocol](requirements.md#method) and run
`cargo bench --locked -p millrace --bench supports --bench requirements --no-run`.
One worker on the same processor, affinity and toolchain. Ranges cover
two processes with one first call and 1,000 timed calls each. The new
[search probe](../../crates/millrace/benches/supports.rs) starts with
the validated lots selection and times derivation, arithmetic bounds,
typing the research query, partition, classification, enumeration of
minimal supports and teardown. No VM, export or random draws enter this probe.
Additional independently named access premises increase candidate count
while keeping 28 regions, the same mandate and identical fund arithmetic.

| Candidates | Masks | Median µs | p99 µs | Allocations + growths | Requested B | Retained B |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4 | 16 | 10.4–10.5 | 12.7–14.7 | 20 + 8 | 12,936 | 4,672 |
| 8 | 256 | 12.8–12.9 | 13.7–16.3 | 20 + 10 | 17,864 | 9,280 |
| 12 | 4,096 | 51.0–53.1 | 72.4–80.4 | 20 + 10 | 79,304 | 70,720 |
| 16 | 65,536 | 543.5 | 681.3–702.6 | 20 + 12 | 1,064,520 | 1,055,296 |

First four-candidate search took 62.5–70.3 µs. Peak process working
set was 6.52 MB. For K candidates the dense table retains two optional
region indexes per mask, 16 bytes here. Propagation costs O(K 2^K)
time and O(2^K) space. The solver stores regions once. For P parameters,
T predicates, D definitions and inputs, S derivation steps and R regions,
partitioning costs O(P (S + T log(T+1)) + R T) after indexed graph
passes, with O(R + T + S + D) additional storage. These bounds assume
one interval variable and a Boolean guard. Duplicate cuts do not probe
growth in R. The example caps work at 4,096 masks and 512 regions.
Larger searches need an explicit budget and may warrant sparse pruning.

Compared with `7854646`, adding ordered bound intersections to fund
validation increased deferred compilation from 3.8 to 4.1 µs median
and added one temporary 1,424 B allocation. This buys cross-root conflict
detection with logarithmic lookup and linear storage per distinct bound
subject. No additional plan storage. Dense checked medians were
306.5–308.8 µs with zero activation heap traffic. The VM checks all
representatives in both domains. Budget refusal, contradictions, guarded
implication, empty subsets and replay run in the release suite.
