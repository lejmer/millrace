"""Compose the draft EBNF with Edition 1 and exercise spelling, not binding."""

import importlib.util
from pathlib import Path
import re
from tempfile import TemporaryDirectory


HERE = Path(__file__).resolve().parent
BASE = HERE.parents[1] / "language"


def load_checker():
    # Keep the draft rules local to this module instance.
    spec = importlib.util.spec_from_file_location("edition_one", BASE / "check.py")
    checker = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(checker)
    return checker


def compose(checker):
    def rules(path):
        text = path.read_text(encoding="utf-8").strip()
        for rule in re.split(r"(?m)(?=^[a-z][a-z-]*\s*=)", text):
            if rule.strip():
                yield rule.split()[0], rule.strip()

    base = dict(rules(BASE / "syntax.ebnf"))
    changes = list(rules(HERE / "syntax.ebnf"))
    checker.require(len(dict(changes)) == len(changes), "Duplicate draft rule")
    checker.require(base.keys() & dict(changes).keys() == {
        "body", "action", "declaration", "event", "actor-type", "actor-item", "template", "coupling", "scenario", "background", "duration", "mechanism", "mechanism-item", "request"
    }, "Unexpected replacement")
    base.update(changes)

    with TemporaryDirectory() as work:
        path = Path(work) / "combined.ebnf"
        path.write_text("\n\n".join(base.values()), encoding="utf-8")
        syntax, literals = checker.grammar(path, "program", checker.LEXICAL)

    # Every additional word is contextual. No extra reserved word or symbol.
    for literal in literals - checker.terminals:
        checker.require(checker.tokenize(literal) == [("identifier", literal)], literal)
    checker.syntax = syntax
    return set(dict(changes))


def main():
    checker = load_checker()
    draft = compose(checker)
    visited = set()

    for name in ("circulation", "production", "market"):
        source = (HERE / f"{name}.mr").read_text(encoding="utf-8")
        witnesses = {}
        ok, _ = checker.accepts(source, witnesses=witnesses)
        checker.require(ok, f"Invalid draft syntax in {name}")
        visited.update(witnesses)
        print(f"Accepted {name}.mr")

    checker.require(draft <= visited, f"Unused rules: {draft - visited}")
    for path in (BASE / "examples").glob("*.mr"):
        checker.require(checker.accepts(path.read_text(encoding="utf-8"))[0], path.name)

    for unit in (
        "model M { in actor: int; out process: int = actor; }",
        "model M { in pop: int; out res: int = pop; }",
        "event Quote<T> { price: T; } mechanism Feed<T> { out event ticks: Quote<T>; }",
        "actor A { sample x: real = UniformOpen(0, 1) shared region; }",
        "mechanism M { on e: T { send x = e; } at 16:00 { next value = 2; } }",
    ):
        checker.require(checker.accepts("module m; " + unit)[0], unit)

    for unit in (
        "scenario S { pop traders: Trader; }",
        "scenario S { population traders: Trader count 10; }",
        "actor A { resource cash: Account<SEK> = account(opening = 50); }",
        "scenario S { link x: a.bid -> b.inbox delay 1; }",
        "actor A { sample x: real = UniformOpen(0, 1); }",
        "mechanism M { process p: Intensity(rate = r); }",
        "mechanism M { every 5 { next x = 1; } }",
        "mechanism M { on e: T { send orders; } }",
        "mechanism M { on e: T { return 1; } }",
        "mechanism M { on e: T { x = 1; } }",
        "func f() -> int { send x = msg; return 0; }",
    ):
        checker.require(not checker.accepts("module m; " + unit)[0], unit)
    print("Draft grammar checks passed. Types, libraries and execution are outside this check.")


if __name__ == "__main__":
    main()
