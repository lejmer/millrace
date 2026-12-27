"""Reconstruct the exported Sundvik ledgers independently, in minor units."""

from collections import Counter
from datetime import timedelta
import csv
import json

from schedule import DAY, END, SECOND, START


INCOME = {
    # Resident group, legal payer, monthly net SEK
    "operators": ("north", 18000),
    "engineers": ("north", 36000),
    "clerks": ("coop", 20000),
    "caretakers": ("homes", 28000),
    "nurses": ("town", 26000),
    "retirees": ("town", 16000),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def rows(data, table):
    with (data / f"{table}.csv").open(encoding="utf-8", newline="") as file:
        yield from csv.DictReader(file)


def series(data):
    manifest = json.loads((data / "manifest.json").read_text(encoding="utf-8"))
    require(manifest["status"] == "completed" and manifest["metadata"]["end_tick"] == END,
            "Expected one complete calendar year")
    require(manifest["metadata"]["pending"] == 0, "Messages still pending")
    result = {}
    for row in rows(data, "series"):
        name = row["name"]
        if name == "lastprice_tape":
            continue  # Closed days can lack a print.
        day = int(row["period"])
        require(int(row["close_tick"]) == (day + 1) * DAY - 1, "Wrong period")
        values = result.setdefault(name, {})
        require(day not in values, f"Duplicate {name} on day {day}")
        values[day] = int(row["integer"])
    require(result and all(set(v) == set(range(365)) for v in result.values()), "Incomplete daily panel")
    return result


def reconcile(data):
    panel = series(data)
    actors = {r["actor_id"]: r["name"] for r in rows(data, "actors")}
    owner = {}
    cash = {}
    for r in rows(data, "accounts"):
        key = r["account_id"]
        owner[key] = actors[r["actor_id"]]
        cash[key] = int(r["opening_minor"])
    residents = {k for k, v in owner.items() if v in INCOME}
    require(len(residents) == 10000, "Incomplete resident roster")
    initial = sum(cash.values())

    def pay(source, destination, amount):
        cash[source] -= amount
        cash[destination] += amount

    wages, rents = Counter(), Counter()
    spending = 0
    for r in rows(data, "payments"):
        a, b, amount = r["from_account"], r["to_account"], int(r["amount_minor"])
        require(r["accepted"] == "true", f"Refused transfer at {r['tick']}")
        pay(a, b, amount)
        date = START + timedelta(days=int(r["tick"]) // DAY)
        if b in residents:
            employer, wage = INCOME[owner[b]]
            require(owner[a] == employer and amount == 100 * wage, f"Wrong income for account {b}")
            require(date.day in (23, 27), f"Unexpected payroll date {date}")
            wages[b, date.month] += 1
        if a in residents and owner[b] == "homes":
            require(amount == 800000, f"Wrong rent for account {a}")
            require(date.day in (24, 28), f"Unexpected rent date {date}")
            rents[a, date.month] += 1
        if a in residents and owner[b] == "coop":
            spending += amount
    for k in residents:
        require(all(wages[k, m] == rents[k, m] == 1 for m in range(1, 13)),
                f"Missing or duplicate monthly income or rent for account {k}")

    mandates = {r["mandate_id"]: r["account_id"] for r in rows(data, "mandates")}
    desks = {r["desk_id"]: r for r in rows(data, "credit_desks")}
    shops = {r["shop_id"]: r for r in rows(data, "workshops")}
    holdings = {r["position_id"]: r for r in rows(data, "positions")}
    stock = {p: int(r["opening"]) for p, r in holdings.items()}
    principal = Counter()
    for r in rows(data, "institutional_events"):
        op, service = r["operation"], r["service_id"]
        if r["accepted"] != "true":
            require(op == "borrow", f"Unexpected service refusal at {r['tick']}")
            continue
        amount = int(r["amount_minor"])
        if op in ("borrow", "repay_available"):
            d = desks[service]
            delta = amount if op == "borrow" else -amount
            pay(d["lender_account"], mandates[d["borrower_mandate"]], delta)
            principal[service] += delta
            require(0 <= principal[service] <= int(d["ceiling_minor"]), "Invalid principal")
        elif op in ("hire", "purchase"):
            s = shops[service]
            sign = 1 if op == "hire" else -1
            pay(mandates[s["producer_mandate"]], s["worker_account"], sign * amount)
            stock[s["position_id"]] += sign * int(r["quantity"])
    require(sum(panel["quantity_packing"].values()) == sum(panel["quantity_procurement"].values()) == 120000,
            "Incomplete wholesale supply")
    for key, d in desks.items():
        require(principal[key] == int(d["outstanding_minor"]) == 0, "Unreconciled facility")

    tickets = {r["ticket_id"]: r["position_id"] for r in rows(data, "tickets")}
    trades = volume = 0
    for r in rows(data, "trades"):
        tick, quantity = int(r["filled_tick"]), int(r["quantity"])
        due = tick + 900 * SECOND
        require(int(r["due_tick"]) == int(r["settled_tick"]) == due, "Late settlement")
        buyer, seller = tickets[r["buy_ticket"]], tickets[r["sell_ticket"]]
        amount = quantity * int(r["price_minor"])
        require(amount == int(r["amount_minor"]), "Incorrect consideration")
        pay(holdings[buyer]["account_id"], holdings[seller]["account_id"], amount)
        stock[buyer] += quantity
        stock[seller] -= quantity
        trades += 1
        volume += quantity

    require(volume == sum(panel["traded_equities"].values()), "Volume mismatch")
    require(trades == sum(panel["traffic_tape"].values()), "Missing print")
    require(stock == {k: int(r["units"]) for k, r in holdings.items()}, "Title mismatch")
    closing = {r["account_id"]: int(r["balance_minor"]) for r in rows(data, "final_balances")}
    require(cash == closing and min(cash.values()) >= 0 and sum(cash.values()) == initial, "Ledger mismatch")
    print(f"\nReconciled {len(cash):,} accounts, {trades:,} trades and {volume:,} shares traded.")
    print(f"Household spending at the cooperative    SEK {spending / 100:,.2f}")
    print(f"Late factory payrolls                   {sum(panel['traffic_late_operators'].values())}")
    print(f"Late operator rents                     {sum(panel['unpaid_operators'].values()):,}")
