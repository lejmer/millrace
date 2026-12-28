# Historical input and reproduction notes

The [CSV](data/eur-sek.csv) contains European Central Bank euro reference
rates for six reference days in January 2024. The table links to the
corresponding notices in the Official Journal of the European Union.
Rates are Swedish kronor per euro. They are reference values and do
not represent executable bid or ask quotes.

| Reference day | SEK per EUR | Official Journal |
| --- | ---: | --- |
| 2024-01-02 | 11.1545 | [C/2024/570](https://eur-lex.europa.eu/eli/C/2024/570/oj/eng) |
| 2024-01-03 | 11.1915 | [C/2024/571](https://eur-lex.europa.eu/eli/C/2024/571/oj/eng) |
| 2024-01-04 | 11.1905 | [C/2024/572](https://eur-lex.europa.eu/eli/C/2024/572/oj/eng) |
| 2024-01-05 | 11.2350 | [C/2024/573](https://eur-lex.europa.eu/eli/C/2024/573/oj/eng) |
| 2024-01-08 | 11.2095 | [C/2024/600](https://eur-lex.europa.eu/eli/C/2024/600/oj/eng) |
| 2024-01-09 | 11.2115 | [C/2024/601](https://eur-lex.europa.eu/eli/C/2024/601/oj/eng) |

**Transformations.** The rate values retain all four decimal places.
We transcribed decimal commas as points. The `reference_day` field
labels a calendar day at midnight UTC in whole seconds from the Millrace
TAI origin. It makes no claim about the intraday fixing time. We assigned
sequence numbers 1 through 6, revision zero, and one simulated release
on 12 January 2024 at 00:00 UTC. We assume no access to the batch before
that instant. This exercise cannot answer what an observer knew during
the reference week. The conversion and fitted statistics are Millrace
calculations. None are ECB estimates.

**Reuse.** Cite the ECB and preserve the source notices. Mark changes
explicitly. This information is available free of charge from the
[ECB](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/eurofxref-graph-sek.en.html).
Check its [conditions of use](https://www.ecb.europa.eu/services/using-our-site/disclaimer/html/index.en.html)
including the notice for paid documents, and the
[EUR-Lex reuse terms](https://eur-lex.europa.eu/content/legal-notice/legal-notice.html?locale=en).
The repository's software licence does not relicense third-party material.

## Independent calculation

For each consecutive pair form the log of the ratio of levels and the
elapsed number of seconds. The estimated mean increment per second is
`ln(11.2115 / 11.1545) / 604800`. Subtract that drift times each interval
from the corresponding increment. Divide each squared residual by its
interval in seconds and take the square root of the mean of those five
values. The results are about 8.427634426e-9 per second and
7.571648607e-6 per square-root second. This tiny sample checks time,
units and arithmetic. It provides little evidence about future returns.
