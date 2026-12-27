"""Reconstruct the exported Sundvik ledgers independently, in minor units."""

import csv
from collections import Counter
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import timedelta
from pathlib import Path
from typing import Final, Self

from schedule import DAY, DAYS, SECOND, START
from simulation import completed_run

# Resident group, legal payer and monthly net SEK.
INCOME: Final = {
    "operators": ("north", 18_000),
    "engineers": ("north", 36_000),
    "clerks": ("coop", 20_000),
    "caretakers": ("homes", 28_000),
    "nurses": ("town", 26_000),
    "retirees": ("town", 16_000),
}

type Row = dict[str, str]
type Panel = dict[str, dict[int, int]]
type MonthlyCounts = Counter[tuple[str, int]]


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def rows(data: Path, table: str) -> Iterator[Row]:
    with (data / f"{table}.csv").open(encoding="utf-8", newline="") as file:
        yield from csv.DictReader(file)


def series(data: Path) -> Panel:
    metadata = completed_run(data)
    require(metadata["pending"] == 0, "Messages still pending")

    panel: Panel = {}

    for row in rows(data, "series"):
        name = row["name"]

        if name == "lastprice_tape":
            continue  # Closed days can lack a print.

        day = int(row["period"])
        require(int(row["close_tick"]) == (day + 1) * DAY - 1, "Wrong period")

        values = panel.setdefault(name, {})
        require(day not in values, f"Duplicate {name} on day {day}")
        values[day] = int(row["integer"])

    days = set(range(DAYS))
    complete = bool(panel) and all(values.keys() == days for values in panel.values())
    require(complete, "Incomplete daily panel")

    return panel


@dataclass
class Ledger:
    """Apply cash and inventory movements without trusting the closing balances."""

    owners: dict[str, str]
    cash: dict[str, int]
    positions: dict[str, Row]
    stock: dict[str, int]

    @classmethod
    def load(cls, data: Path) -> Self:
        actors = {row["actor_id"]: row["name"] for row in rows(data, "actors")}
        owners: dict[str, str] = {}
        cash: dict[str, int] = {}

        for row in rows(data, "accounts"):
            account = row["account_id"]
            owners[account] = actors[row["actor_id"]]
            cash[account] = int(row["opening_minor"])

        positions = {row["position_id"]: row for row in rows(data, "positions")}
        stock = {key: int(row["opening"]) for key, row in positions.items()}

        return cls(owners, cash, positions, stock)

    def pay(self, source: str, destination: str, amount: int) -> None:
        self.cash[source] -= amount
        self.cash[destination] += amount

    def verify_closing(self, data: Path, opening_total: int) -> None:
        balances = {
            row["account_id"]: int(row["balance_minor"]) for row in rows(data, "final_balances")
        }
        units = {key: int(row["units"]) for key, row in self.positions.items()}

        require(self.stock == units, "Title mismatch")
        require(self.cash == balances, "Ledger mismatch")
        require(min(self.cash.values()) >= 0, "Negative closing balance")
        require(sum(self.cash.values()) == opening_total, "Cash was created or lost")


def check_contracts(residents: set[str], wages: MonthlyCounts, rents: MonthlyCounts) -> None:
    for account in residents:
        for month in range(1, 13):
            require(
                wages[account, month] == rents[account, month] == 1,
                f"Missing or duplicate income or rent for account {account} in month {month}",
            )


def payments(data: Path, ledger: Ledger) -> int:
    """Check all household contracts and return annual spending at the cooperative."""
    residents = {account for account, owner in ledger.owners.items() if owner in INCOME}
    require(len(residents) == 10_000, "Incomplete resident roster")

    wages: MonthlyCounts = Counter()
    rents: MonthlyCounts = Counter()
    spending = 0

    for row in rows(data, "payments"):
        source = row["from_account"]
        destination = row["to_account"]
        amount = int(row["amount_minor"])
        tick = int(row["tick"])

        require(row["accepted"] == "true", f"Refused transfer at {tick}")
        ledger.pay(source, destination, amount)

        date = START + timedelta(days=tick // DAY)

        if destination in residents:
            employer, wage = INCOME[ledger.owners[destination]]

            require(
                ledger.owners[source] == employer and amount == 100 * wage,
                f"Wrong income for account {destination}",
            )
            require(date.day in (23, 27), f"Unexpected payroll date {date}")
            wages[destination, date.month] += 1

        if source not in residents:
            continue

        if ledger.owners[destination] == "homes":
            require(amount == 800_000, f"Wrong rent for account {source}")
            require(date.day in (24, 28), f"Unexpected rent date {date}")
            rents[source, date.month] += 1

        elif ledger.owners[destination] == "coop":
            spending += amount

    check_contracts(residents, wages, rents)

    return spending


def institutions(data: Path, ledger: Ledger, panel: Panel) -> None:
    mandates = {row["mandate_id"]: row["account_id"] for row in rows(data, "mandates")}
    desks = {row["desk_id"]: row for row in rows(data, "credit_desks")}
    shops = {row["shop_id"]: row for row in rows(data, "workshops")}
    principal: Counter[str] = Counter()

    for row in rows(data, "institutional_events"):
        operation = row["operation"]
        service = row["service_id"]

        if row["accepted"] != "true":
            tick = row["tick"]
            require(operation == "borrow", f"Unexpected service refusal at {tick}")
            continue

        # Order submissions change cash and title only through settled trades.
        if operation in ("ioc", "replace_pair"):
            continue

        amount = int(row["amount_minor"])

        if operation in ("borrow", "repay_available"):
            desk = desks[service]
            delta = amount if operation == "borrow" else -amount

            ledger.pay(desk["lender_account"], mandates[desk["borrower_mandate"]], delta)
            principal[service] += delta

            require(0 <= principal[service] <= int(desk["ceiling_minor"]), "Invalid principal")

        elif operation in ("hire", "purchase"):
            shop = shops[service]
            sign = 1 if operation == "hire" else -1

            ledger.pay(mandates[shop["producer_mandate"]], shop["worker_account"], sign * amount)
            ledger.stock[shop["position_id"]] += sign * int(row["quantity"])

        else:
            raise ValueError(f"Unrecognised institutional operation {operation}")

    packed = sum(panel["quantity_packing"].values())
    purchased = sum(panel["quantity_procurement"].values())
    require(packed == purchased == 120_000, "Incomplete wholesale supply")

    for key, desk in desks.items():
        require(principal[key] == int(desk["outstanding_minor"]) == 0, "Unreconciled facility")


def settlements(data: Path, ledger: Ledger, panel: Panel) -> tuple[int, int]:
    tickets = {row["ticket_id"]: row["position_id"] for row in rows(data, "tickets")}
    trades = 0
    volume = 0

    for row in rows(data, "trades"):
        due = int(row["filled_tick"]) + 900 * SECOND
        require(int(row["due_tick"]) == int(row["settled_tick"]) == due, "Late settlement")

        quantity = int(row["quantity"])
        amount = quantity * int(row["price_minor"])
        require(amount == int(row["amount_minor"]), "Incorrect consideration")

        buyer = tickets[row["buy_ticket"]]
        seller = tickets[row["sell_ticket"]]

        ledger.pay(
            ledger.positions[buyer]["account_id"],
            ledger.positions[seller]["account_id"],
            amount,
        )

        ledger.stock[buyer] += quantity
        ledger.stock[seller] -= quantity

        trades += 1
        volume += quantity

    require(volume == sum(panel["traded_equities"].values()), "Volume mismatch")
    require(trades == sum(panel["traffic_tape"].values()), "Missing print")

    return trades, volume


def reconcile(data: Path) -> None:
    panel = series(data)
    ledger = Ledger.load(data)
    opening_total = sum(ledger.cash.values())

    spending = payments(data, ledger)
    institutions(data, ledger, panel)
    trades, volume = settlements(data, ledger, panel)

    ledger.verify_closing(data, opening_total)

    accounts = len(ledger.cash)
    late_payrolls = sum(panel["traffic_late_operators"].values())
    late_rents = sum(panel["unpaid_operators"].values())

    print(f"\nReconciled {accounts:,} accounts, {trades:,} trades and {volume:,} shares traded.")
    print(f"Household spending at the cooperative    SEK {spending / 100:,.2f}")
    print(f"Late factory payrolls                   {late_payrolls}")
    print(f"Late operator rents                     {late_rents:,}")
