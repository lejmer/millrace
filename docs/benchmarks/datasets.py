"""Independent DuckDB and Python CSV readers for the CLI dataset contract."""
import csv
import hashlib
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

import duckdb

from circulation import CLI, ROOT


def decode(field, value):
    if value == r"\N":
        assert field["nullable"]
        return None
    kind = field["kind"]
    if kind == "utf8":
        return value[1:] if value.startswith("\\\\") else value
    if kind == "bool":
        return {"true": True, "false": False}[value]
    return (float if kind == "f64" else int)(value)


def read(directory):
    manifest = json.loads((directory / "manifest.json").read_bytes())
    assert manifest["version"] == 1
    data = {}
    for table in manifest["tables"]:
        rows = []
        for part in table.get("parts", [table]):
            path = directory / part["file"]
            assert path.stat().st_size == part["bytes"]
            assert hashlib.sha256(path.read_bytes()).hexdigest() == part["sha256"]
            fields = table["columns"]
            names = [f["name"] for f in fields]
            if manifest["format"] == "parquet":
                relation = duckdb.read_parquet(str(path))
                assert relation.columns == names
                chunk = relation.fetchall()
            else:
                with path.open(encoding="utf-8", newline="") as stream:
                    reader = csv.reader(stream)
                    assert next(reader) == names
                    chunk = [tuple(decode(f, v) for f, v in zip(fields, row, strict=True))
                            for row in reader]
            assert len(chunk) == part["rows"]
            rows.extend(chunk)
        assert len(rows) == table["rows"]
        key = [names.index(k) for k in table["key"]]
        assert len({tuple(row[i] for i in key) for row in rows}) == len(rows)
        data[table["name"]] = rows
    return data


def run(target, *options, success=True):
    cmd = [CLI, "simulate", "docs/language/examples/turns.mr",
           "--manifest", "examples/dynamics/turns.json", "--through", "315359999",
           "-o", target, "--format=json", *options]
    result = subprocess.run(cmd, cwd=ROOT, capture_output=True)
    assert (result.returncode == 0) == success, result.stderr
    return result.stdout


def verify(work):
    parquet, csv_dir = work / "default", work / "csv"
    a = run(parquet)
    b = run(csv_dir, "--output-format=csv", "--batch-rows=257", "--locale=sv")
    assert a == b
    expected = read(parquet)
    assert expected == read(csv_dir)
    assert expected["payments"][1][4] == 2**63
    assert len(expected["payments"]) == 7300
    assert len(expected["deliveries"]) == 7300
    assert sum(p[-2] for p in expected["payments"] if p[-1]) > 0
    assert [b[1] for b in expected["final_balances"]] == [100, 900]

    split = work / "split"
    assert run(split, "--tables=payments", "--batch-rows=28") == a
    assert (split / "payments.000001.parquet").exists()
    assert read(split)["payments"] == expected["payments"]

    save = work / "cut.mrc"
    options = ["--tables=payments", "--columns=payments.amount_minor,payments.accepted"]
    run(work / "prefix", *options, "--pause-after", "43200", "0", "--save", save)
    run(work / "suffix", *options, "--resume", save)
    start, end = read(work / "prefix"), read(work / "suffix")
    assert {"actors", "accounts", "units", "routes"} <= start.keys()
    assert start["payments"] + end["payments"] == [
        (*p[:2], *p[-2:]) for p in expected["payments"]
    ]
    assert len(start["payments"]) == 2
    prefix, suffix = (json.loads((work / d / "manifest.json").read_bytes())
                      for d in ("prefix", "suffix"))
    assert prefix["status"] == "paused" and suffix["status"] == "completed"
    before, after = prefix["metadata"], suffix["metadata"]
    assert before["end_sequence"] == after["after_sequence"]
    assert before["checkpoint_sha256"] == after["resumed_from_sha256"]
    assert before["plan_sha256"] == after["plan_sha256"]
    run(parquet, success=False)
    assert expected == read(parquet)
    run(work / "bad", "--tables=typo", success=False)
    assert not (work / "bad").exists()
    print("Parquet, CSV, full IDs, checksums, projection and segmented replay passed")


def verify_commands(work):
    fund = "docs/language/examples/rebalancing.mr"
    credit = "examples/research/credit.mr"
    other = work / "changed.mr"
    other.write_text((ROOT / fund).read_text(encoding="utf-8").replace("100_000", "50_000"),
                     encoding="utf-8")
    edge = work / "edge.json"
    job = json.loads((ROOT / "examples/research/credit.json").read_bytes())
    special = r"\\N" + ', "SEK"\nÅ'
    extremes = [-(2**63), 2**63 - 1, -1, 0, 2]
    job["rules"][0].update(statement=special, alternatives=extremes, end=2**64 - 1)
    edge.write_text(json.dumps(job), encoding="utf-8")
    population = "docs/language/examples/population.mr"
    commands = [
        ["simulate", population, "--manifest", "examples/dynamics/population.json", "--through", "0"],
        ["simulate", "examples/dynamics/funding.mr", "--through", "57720"],
        ["simulate", fund, "--manifest", "examples/markets/fund.json", "--through", "12"],
        ["research", credit, "--manifest", edge, "--assumptions"],
        ["check", fund],
        ["run", credit, "Credit", "funds=5", "reserve=1"],
        ["eval", "docs/language/examples/algebra.mr", "estimate"],
        ["inspect", fund, "RebalancingFund", "--out", "buy_shares"],
        ["study", fund, "LotSizeEffect"],
        ["study", fund, "SufficientConditions"],
        ["study", fund, "FirstBuyLot"],
        ["compare", fund, other, "LotSizeEffect"],
        ["research", credit],
        ["research", credit, "--assumptions"],
    ]
    for i, args in enumerate(commands):
        def export(name, *options):
            dest = work / f"{i}-{name}"
            result = subprocess.run([CLI, *args, "-o", dest, *options], cwd=ROOT,
                                    capture_output=True)
            assert result.returncode == 0, (args, result.stderr)
            return read(dest)

        tables = export("default")
        assert tables == export("csv", "--output-format=csv", "--batch-rows=2", "--locale=sv")
        if population in args:
            members = {actor: key for actor, _, name, key in tables["actors"] if name == "workers"}
            assert sorted(members.values()) == list(range(12))
            assert len(tables["deliveries"]) == 37
            final = {row[0]: row[2] for row in tables["final_state"]}
            cells = {(members[actor], name): final[slot] for slot, actor, name, *_ in tables["states"]}
            for key in members.values():
                assert cells[key, "clock.worked"] == cells[key, "schedule.planned"]
            assert len(set(cells.values())) > 1
        if args[0] == "eval":
            assert [r[5:7] for r in tables["values"][1:]] == [(7, 10), (7, 10)]
        if edge in args:
            row = next(r for r in tables["assumptions"] if r[0] == "desk.reserve")
            assert row[4] == special and row[9] == 2**64 - 1
            assert [r[-1] for r in tables["references"] if r[2] == "alternative"] == extremes
        if args[0] == "compare":
            assert {r[1] for r in tables["differences"]} == {"left", "right"}
    print("All analytical commands agree across formats and locales")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        verify(Path(directory))
        verify_commands(Path(directory))
