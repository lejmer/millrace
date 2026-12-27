"""Expand the synthetic 2025 UTC calendar into ordinary Millrace job pins."""

import json
import sys
from datetime import date, timedelta
from pathlib import Path
from typing import Final, TypedDict

HERE: Final = Path(__file__).resolve().parent
START: Final = date(2025, 1, 1)
DAYS: Final = 365
SECOND: Final = 1_000_000
DAY: Final = 86_400 * SECOND
END: Final = DAYS * DAY - 1

CLOSED: Final = {
    (1, 1),
    (4, 18),
    (4, 21),
    (5, 1),
    (6, 20),
    (12, 24),
    (12, 25),
    (12, 26),
    (12, 31),
}

PAYROLLS: Final = (
    "north.payroll",
    "north.skilled",
    "coop.payroll",
    "homes.payroll",
    "town.payroll",
    "town.pension",
)

MARKET_PHASES: Final = (
    ("opening", 9, 0),
    ("midday", 10, 0),
    ("closing", 15, 30),
    ("bell", 16, 30),
)

type Replay = dict[str, list[int]]


# Only the fields the calendar and policy edit. Millrace owns the full schema.
class Scenario(TypedDict):
    realisation: dict[str, int]


class Clocks(TypedDict):
    max_error_ns: int
    replay: Replay


class Book(TypedDict):
    sessions: list[list[int]]


class Desk(TypedDict):
    ceiling: int


class Services(TypedDict):
    books: dict[str, Book]
    desks: dict[str, Desk]


class Metrics(TypedDict):
    arm: str


class Economy(TypedDict):
    services: Services
    metrics: Metrics
    clocks: Clocks


class Job(TypedDict):
    scenario: Scenario
    economy: Economy


class Policy(TypedDict):
    arm: str
    changes: dict[str, int]


def tick(day: date, hour: int, minute: int = 0) -> int:
    return (day - START).days * DAY + (60 * hour + minute) * 60 * SECOND


def contract_dates() -> Replay:
    replay: Replay = {}

    def monthly(site: str, day: int, hour: int) -> None:
        replay[site] = [tick(date(START.year, month, day), hour) for month in range(1, 13)]

    monthly("north.factory.cycle", 3, 6)
    monthly("coop.store.procurement", 4, 8)
    monthly("north.catering.dates", 5, 9)
    monthly("foreign.power.dates", 8, 10)
    monthly("town.levy.dates", 12, 9)
    monthly("north.sales.dates", 19, 7)

    for firm, review_day in (("north", 21), ("coop", 2)):
        monthly(f"{firm}.line.review", review_day, 14)
        monthly(f"{firm}.line.closeMonth", 28, 17)

    for bank in ("coastBank", "unionBank"):
        monthly(f"{bank}.billing.dates", 28, 13)

    for role in PAYROLLS:
        monthly(f"{role}.deadline", 23, 8)
        monthly(f"{role}.catchup", 27, 8)

    monthly("homes.lease.dates", 24, 8)
    monthly("coop.checkout.dates", 25, 16)
    monthly("homes.retry.dates", 28, 10)

    return replay


def schedule_market(book: Book, replay: Replay) -> None:
    dates = (START + timedelta(days=index) for index in range(DAYS))
    days = [day for day in dates if day.weekday() < 5 and (day.month, day.day) not in CLOSED]

    book["sessions"] = [[tick(day, 9), tick(day, 16, 30)] for day in days]

    for phase, hour, minute in MARKET_PHASES:
        replay[f"engineers.market.{phase}"] = [tick(day, hour, minute) for day in days]

    replay["fund.manager.rebalance"] = [tick(day, 16, 10) for day in days]
    replay["dealer.maker.refresh"] = [
        tick(day, 9) + slot * 15 * 60 * SECOND for day in days for slot in range(30)
    ]


def apply_bridge(economy: Economy) -> None:
    """Apply the same single change as the paired policy study."""
    policy: Policy = json.loads((HERE / "bridge.json").read_text(encoding="utf-8"))
    path = "/economy/services/desks/northLine/ceiling"

    if set(policy["changes"]) != {path}:
        raise ValueError("Expected the payroll ceiling intervention")

    economy["services"]["desks"]["northLine"]["ceiling"] = policy["changes"][path]
    economy["metrics"]["arm"] = policy["arm"]


def job(replicate: int = 0, *, bridge: bool = False) -> Job:
    manifest: Job = json.loads((HERE / "terms.json").read_text(encoding="utf-8"))
    manifest["scenario"]["realisation"]["replicate"] = replicate

    economy = manifest["economy"]
    replay = contract_dates()
    schedule_market(economy["services"]["books"]["equities"], replay)
    economy["clocks"] = {"max_error_ns": 1_000, "replay": replay}

    if bridge:
        apply_bridge(economy)

    return manifest


if __name__ == "__main__":
    Path(sys.argv[1]).write_text(json.dumps(job()), encoding="utf-8")
