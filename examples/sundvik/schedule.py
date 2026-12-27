"""Expand the synthetic 2025 UTC calendar into ordinary Millrace job pins."""

from datetime import date, timedelta
import json
from pathlib import Path


HERE = Path(__file__).resolve().parent
START = date(2025, 1, 1)
SECOND = 1_000_000
DAY = 86400 * SECOND
END = 365 * DAY - 1
CLOSED = {(1, 1), (4, 18), (4, 21), (5, 1), (6, 20), (12, 24), (12, 25), (12, 26), (12, 31)}


def tick(day, hour, minute=0):
    return (day - START).days * DAY + (60 * hour + minute) * 60 * SECOND


def job(replicate=0):
    manifest = json.loads((HERE / "terms.json").read_text(encoding="utf-8"))
    manifest["scenario"]["realisation"]["replicate"] = replicate
    economy = manifest["economy"]
    replay = {}
    economy["clocks"] = {"max_error_ns": 1000, "replay": replay}

    def monthly(site, day, hour):
        replay[site] = [tick(date(2025, month, day), hour) for month in range(1, 13)]

    monthly("north.factory.cycle", 3, 6)
    monthly("coop.store.procurement", 4, 8)
    monthly("north.catering.dates", 5, 9)
    monthly("foreign.power.dates", 8, 10)
    monthly("town.levy.dates", 12, 9)
    monthly("north.sales.dates", 19, 7)

    for firm in ("north", "coop"):
        monthly(f"{firm}.line.review", 21 if firm == "north" else 2, 14)
        monthly(f"{firm}.line.closeMonth", 28, 17)
    for bank in ("coastBank", "unionBank"):
        monthly(f"{bank}.billing.dates", 28, 13)
    for role in ("north.payroll", "north.skilled", "coop.payroll",
                 "homes.payroll", "town.payroll", "town.pension"):
        monthly(f"{role}.deadline", 23, 8)
        monthly(f"{role}.catchup", 27, 8)

    monthly("homes.lease.dates", 24, 8)
    monthly("coop.checkout.dates", 25, 16)
    monthly("homes.retry.dates", 28, 10)

    dates = (START + timedelta(days=i) for i in range(365))
    days = [d for d in dates if d.weekday() < 5 and (d.month, d.day) not in CLOSED]
    book = economy["services"]["books"]["equities"]
    book["sessions"] = [[tick(d, 9), tick(d, 16, 30)] for d in days]
    for site, h, m in (("opening", 9, 0), ("midday", 10, 0),
                       ("closing", 15, 30), ("bell", 16, 30)):
        replay[f"engineers.market.{site}"] = [tick(d, h, m) for d in days]
    replay["fund.manager.rebalance"] = [tick(d, 16, 10) for d in days]
    replay["dealer.maker.refresh"] = [
        tick(d, 9) + slot * 15 * 60 * SECOND for d in days for slot in range(30)
    ]
    return manifest


if __name__ == "__main__":
    import sys

    Path(sys.argv[1]).write_text(json.dumps(job()), encoding="utf-8")
