"""Compare a direct scan with the same nullable Int64 column via Arrow."""

from statistics import median
from time import perf_counter_ns
from typing import Final

import duckdb

ROWS: Final = 1 << 20
RUNS: Final = 9


def measure(every: int) -> None:
    expr = "i" if every == 0 else f"if(i % {every} = 0, NULL, i)"

    with duckdb.connect() as source, duckdb.connect() as consumer:
        source.execute("set threads = 1")
        consumer.execute("set threads = 1")
        source.execute(f"create table tape as select {expr} as v from range({ROWS}) t(i)")

        for arrow in (False, True):
            times: list[float] = []

            for _ in range(RUNS):
                start = perf_counter_ns()
                tape = source.table("tape")

                if arrow:
                    tape = consumer.from_arrow(tape.__arrow_c_stream__())

                result = tape.aggregate("count(v), sum(v)").fetchall()[0]
                times.append((perf_counter_ns() - start) / ROWS)

                missing = ROWS // every if every else 0
                total = ROWS * (ROWS - 1) // 2 - every * missing * (missing - 1) // 2

                if result != (ROWS - missing, total if missing < ROWS else None):
                    raise ValueError(result)

            print(f"{every=} {arrow=} {median(times):.3f} ns/row")


if __name__ == "__main__":
    for frequency in (0, 16, 2, 1):
        measure(frequency)
