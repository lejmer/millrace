"""Reproduce the Rust parser's production mutation index from the published EBNF."""
from check import HERE, accepts, syntax, tokenize, require, lex, pattern, program_sources
import re
import sys


def lexical():
    examples = {
        "source": ("module m;", "module m;\0"), "trivia": ("// Hi", "#"),
        "spacing": ("\n", "\v"), "space": (" ", "\u00a0"), "tab": ("\t", "\v"),
        "line-end": ("\r\n", "\r"), "comment": ("//", "#"), "comment-char": ("€", "\0"),
        "token": ("x", "_"), "word": ("X9_", "_X"), "letter": ("a", "æ"),
        "digit": ("2", "²"), "digits": ("2_3", "2__3"), "clock": ("23:59", "2:03"),
        "integer": ("123", "123_"), "decimal": ("1.2_3", "1."),
        "string": ('"a"', '"a'), "string-char": ("€", "\0"),
        "escape": ("\\r", "\\x"), "symbol": ("^=", "&"),
    }
    require(examples.keys() == lex.keys(), "Missing lexical case")
    for rule, (good, bad) in examples.items():
        rx = re.compile(pattern(lex[rule]))
        require(rx.fullmatch(good) and not rx.fullmatch(bad), rule)


def cases():
    covered = {}
    seen = set()
    for path in program_sources():
        source = path.read_text(encoding="utf-8")
        witnesses = {}
        require(accepts(source, witnesses=witnesses)[0], path.name)
        tokens = [text for _, text in tokenize(source)]
        for rule, spans in witnesses.items():
            if rule in covered:
                continue
            for start, end in spans:
                pos = next((i for i in range(start, end)
                            if (path, i) not in seen), None)
                if pos is None:
                    continue
                replacement = ")" if tokens[pos] == ";" else ";"
                mutant = " ".join(tokens[:pos] + [replacement] + tokens[pos+1:])
                if accepts(mutant)[0]:
                    continue
                relative = path.relative_to(HERE.parents[1]).as_posix()
                covered[rule] = f"{rule} {relative} {pos} {tokens[pos]} {replacement}\n"
                seen.add((path, pos))
                break
    require(covered.keys() == syntax.keys(), f"Missing {syntax.keys() - covered.keys()}")
    return "".join(covered[k] for k in sorted(covered))


if __name__ == "__main__":
    index = HERE / "mutations.txt"
    lexical()
    expected = cases()
    if sys.argv[1:] == ["--write"]:
        index.write_bytes(expected.encode("utf-8"))
    require(index.read_text(encoding="utf-8") == expected, "Regenerate with --write")
    print(f"{len(syntax)} successful syntax witnesses and rejected mutations")
