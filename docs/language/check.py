"""Check the published grammars and examples. No Millrace compiler required."""

from functools import cache
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent
LEXICAL = {"identifier", "decimal", "integer", "string", "clock"}
CONTEXTUAL = {
    "link", "start", "send", "actor", "role", "res", "initial", "institutional",
    "behavioural", "observation", "command", "pop", "count", "sample", "uses",
    "every", "after", "process", "nanoseconds", "microseconds", "milliseconds",
    "independent", "shared", "state", "next", "origin",
    "dataset", "mapping", "data", "via", "key", "time", "available", "revision",
    "nanosecond", "microsecond", "millisecond", "second", "minute", "hour", "day", "days",
}
META = re.compile(r'\s*("(?:\\.|[^"\\])*"|\? \[[^\n]*?\] \?|[a-z][a-z-]*|[=;|(){}\[\]])')


def program_sources():
    paths = [*(HERE / "examples").glob("*.mr"), *(HERE.parents[1] / "stdlib/std").glob("*.mr")]
    return sorted(paths, key=lambda p: (p.name, p.parent.name))


def require(ok, message):
    if not ok:
        raise ValueError(message)


def grammar(file, start, external=()):
    """Read the EBNF dialect in README.md. Keep grouping and option semantics."""
    source = (HERE / file).read_text(encoding="utf-8").strip()
    tokens = []
    pos = 0
    while pos < len(source):
        m = META.match(source, pos)
        require(m, f"{file}: bad EBNF at {source[pos:pos + 40]!r}")
        tokens.append(m[1])
        pos = m.end()
    tokens.append("")
    at = 0
    rules = {}
    literals = set()

    def take(expected=None):
        nonlocal at
        item = tokens[at]
        require(item and expected in (None, item), f"{file}: expected {expected}, found {item!r}")
        at += 1
        return item

    def choice():
        branches = []
        while True:
            parts = []
            while tokens[at] not in {";", "|", ")", "]", "}"}:
                token = take()
                if token in {"(", "[", "{"}:
                    parts.append((token, choice()))
                    take({"(": ")", "[": "]", "{": "}"}[token])
                elif token.startswith('"'):
                    literal = json.loads(token)
                    require(literal, "Empty literal")
                    literals.add(literal)
                    parts.append(("literal", literal))
                elif token.startswith("?"):
                    require(file == "lexical.ebnf", "Character class in syntax")
                    parts.append(("class", token[2:-2]))
                else:
                    parts.append(("name", token))
            require(parts, f"{file}: empty alternative")
            branches.append(("seq", tuple(parts)))
            if tokens[at] != "|":
                return ("alt", tuple(branches))
            take("|")

    while tokens[at]:
        name = take()
        require(re.fullmatch("[a-z][a-z-]*", name) and name not in rules and name not in external,
                f"{file}: invalid or repeated rule {name}")
        take("=")
        rules[name] = choice()
        take(";")

    seen = set(external)

    def visit(node):
        kind, arg = node
        if kind == "name" and arg not in seen:
            require(arg in rules, f"{file}: undefined {arg}")
            seen.add(arg)
            visit(rules[arg])
        if kind in {"alt", "seq"}:
            for child in arg:
                visit(child)
        if kind in {"(", "[", "{"}:
            visit(arg)

    visit(("name", start))
    require(seen >= rules.keys(), f"{file}: unreachable {rules.keys() - seen}")
    return rules, literals


lex, _ = grammar("lexical.ebnf", "source")
syntax, terminals = grammar("syntax.ebnf", "program", LEXICAL)
reserved = {t for t in terminals if t.isalpha()} - CONTEXTUAL


def pattern(node):
    kind, arg = node
    if kind == "name":
        return pattern(lex[arg])
    if kind == "literal":
        return re.escape(arg)
    if kind == "class":
        return arg
    if kind in ("alt", "seq"):
        return "(?:" + ("|" if kind == "alt" else "").join(map(pattern, arg)) + ")"
    return "(?:" + pattern(arg) + ")" + {"{": "*", "[": "?", "(": ""}[kind]


def categories(name):
    for kind, alternatives in lex[name][1]:
        require(kind == "seq" and len(alternatives) == 1, name)
        yield alternatives[0][1]


skip = set(categories("trivia"))
patterns = [(k, re.compile(pattern(lex[k]))) for k in sorted(skip) + list(categories("token"))]


def tokenize(source):
    result = []
    pos = 0
    while pos < len(source):
        matches = [(m.end(), k) for k, rx in patterns if (m := rx.match(source, pos))]
        if not matches:
            raise ValueError(f"Bad token at character {pos}")
        end, name = max(matches)
        raw = source[pos:end]
        if name not in skip:
            if name == "word":
                name = "keyword" if raw in reserved else "identifier"
            result.append((name, raw))
        pos = end
    return result


def accepts(source, entry="program", witnesses=None):
    tokens = tokenize(source)
    used = set()

    @cache
    def match(node, i):
        kind, arg = node
        if kind == "name" and arg in syntax:
            used.add(arg)
            return match(syntax[arg], i)
        if kind in ("literal", "name"):
            if i < len(tokens) and tokens[i][kind == "literal"] == arg:
                return {i + 1}
            return set()
        if kind == "alt":
            return set().union(*(match(child, i) for child in arg))
        if kind == "seq":
            ends = {i}
            for child in arg:
                ends = {end for start in ends for end in match(child, start)}
                if not ends:
                    break
            return ends
        if kind == "(":
            return match(arg, i)
        if kind == "[":
            return {i} | match(arg, i)
        reached, pending = {i}, [i]
        while pending:
            start = pending.pop()
            ends = match(arg, start)
            require(start not in ends, "Empty repetition")
            pending.extend(ends - reached)
            reached.update(ends)
        return reached

    ok = len(tokens) in match(("name", entry), 0)
    if ok and witnesses is not None:
        trace(("name", entry), 0, len(tokens), match, witnesses)
    match.cache_clear()
    return ok, used


def trace(node, start, end, match, witnesses):
    """Walk only successful paths. Failed lookahead is not a production hit."""
    if start == end:
        return
    kind, arg = node
    if kind == "name" and arg in syntax:
        witnesses.setdefault(arg, []).append((start, end))
        trace(syntax[arg], start, end, match, witnesses)
    elif kind == "alt":
        child = next(c for c in arg if end in match(c, start))
        trace(child, start, end, match, witnesses)
    elif kind == "seq":
        for i, child in enumerate(arg):
            rest = ("seq", arg[i+1:])
            stop = next(j for j in sorted(match(child, start), reverse=True)
                        if j <= end and end in match(rest, j))
            trace(child, start, stop, match, witnesses)
            start = stop
    elif kind in ("[", "("):
        trace(arg, start, end, match, witnesses)
    elif kind == "{":
        while start < end:
            stop = next(j for j in sorted(match(arg, start), reverse=True)
                        if j <= end and end in match(node, j))
            trace(arg, start, stop, match, witnesses)
            start = stop


def check():
    for literal in terminals:
        tokens = tokenize(literal)
        require(len(tokens) == 1 and tokens[0][1] == literal, f"Unlexable terminal {literal}")
    require(tokenize("1..=2// hi\r\n3.2") ==
            [("integer", "1"), ("symbol", "..="), ("integer", "2"), ("decimal", "3.2")],
            "Broken range, comment or decimal boundary")
    for op in ("\\", "\\=", "@", "@=", "^", "^=", "'", "?"):
        require(tokenize(op) == [("symbol", op)], f"Incorrect operator boundary {op}")
    require(tokenize("A'==B")[1:3] == [("symbol", "'"), ("symbol", "==")],
            "Transpose consumed equality")
    tested = set()
    for path in program_sources():
        source = path.read_bytes().decode("utf-8")
        ok, visited = accepts(source)
        require(ok, f"Rejected program {path.name}")
        tested.update(visited)
        print("Accepted", path.name)
    design = (HERE.parent / "design" / "syntax.md").read_text(encoding="utf-8")
    blocks = re.findall(r"```text\n(.*?)\n```", design, re.S)
    require(blocks and blocks[-1] == (HERE / "examples" / "rebalancing.mr").read_text(
        encoding="utf-8").rstrip(), "Fund example drifted")
    for block in blocks:
        wrapped = "module example;\n" + block
        require(any(accepts(s)[0] for s in (block, wrapped, "module m; model M {" + block + "}")),
                f"Bad guide fragment {block[:50]}")
    cases = (HERE / "conformance.md").read_text(encoding="utf-8")
    index = cases.split("## Production index\n")[1].split("\n## ")[0]
    indexed = re.findall(r"`([a-z-]+)`", index)
    require(sorted(indexed) == sorted([*lex, *syntax]), "Incomplete or repeated production index")
    units = [block for path in sorted(HERE.glob("*.md"))
             for block in re.findall(r"```mr\n(.*?)\n```", path.read_text(encoding="utf-8"), re.S)]
    require(units, "Missing conformance cases")
    for source in units:
        require(accepts(source)[0], f"Syntax failure in semantic case {source[:50]}")
    malformed = (HERE / "invalid.txt").read_text(encoding="utf-8").splitlines()
    require(any(malformed), "Missing negative cases")
    for source in malformed:
        if not source:
            continue
        try:
            ok, _ = accepts(source)
        except ValueError as exc:
            if not str(exc).startswith("Bad token"):
                raise
            continue
        require(not ok, f"Accepted malformed source {source}")
    print(f"{len(lex)} lexical and {len(syntax)} syntax rules, {len(blocks)} guide examples")
    print(f"{len(units)} conformance units parsed, {sum(map(bool, malformed))} malformed units rejected")
    require(tested == syntax.keys(), f"Unvisited rules {syntax.keys() - tested}")
    coverage = (HERE.parent / "design" / "frontend-coverage.md").read_text(encoding="utf-8")
    columns = [row.split("|")[1] for row in coverage.splitlines() if row.startswith("| `")]
    mapped = re.findall(r"`([a-z-]+)`", " ".join(columns))
    require(sorted(mapped) == sorted(indexed), "Frontend coverage matrix drifted")
    print("All grammar checks passed")


if __name__ == "__main__":
    check()
