"""Verify Edition 1 reference answers with exact, independent certificates."""

from fractions import Fraction
import json
from pathlib import Path


def rank(rows):
    """Count pivots with exact row elimination. Inputs are small rational fixtures."""
    rows = [list(row) for row in rows]
    count = 0
    for column in range(len(rows[0])):
        pivot = next((i for i in range(count, len(rows)) if rows[i][column]), None)
        if pivot is None:
            continue
        rows[count], rows[pivot] = rows[pivot], rows[count]
        for i in range(count + 1, len(rows)):
            factor = rows[i][column] / rows[count][column]
            rows[i] = [x - factor * y for x, y in zip(rows[i], rows[count], strict=True)]
        count += 1
    return count


def matrix(cell):
    values = json.loads(cell.strip("`"))
    return [[Fraction(value) for value in row] for row in values]


def verify(a, b, x, r):
    # For each proposed solution x, least squares requires A^T (Ax - b) = 0.
    # Among minimisers, x is minimum norm exactly when it lies in row(A).
    if len(a) != len(b) or len(a[0]) != len(x) or rank(a) != r:
        return False
    for rows in (a, b, x):
        if any(len(row) != len(rows[0]) for row in rows):
            return False
    for rhs, solution in zip(zip(*b), zip(*x), strict=True):
        if rank([*a, solution]) != r:
            return False
        residual = [
            sum(c * v for c, v in zip(row, solution, strict=True)) - d
            for row, d in zip(a, rhs, strict=True)
        ]
        if any(sum(c * v for c, v in zip(col, residual, strict=True)) for col in zip(*a)):
            return False
    return True


def check():
    source = Path(__file__).with_name("conformance.md").read_text(encoding="utf-8")
    section = source.split("## Linear system oracles\n")[1].split("\n## ")[0]
    rows = [line for line in section.splitlines() if line.startswith("| ")][2:]
    if len(rows) < 10:
        raise ValueError("Missing solve fixtures")
    for row in rows:
        name, a, b, r, x = [part.strip() for part in row.split("|")[1:-1]]
        if not verify(matrix(a), matrix(b), matrix(x), int(r)):
            raise ValueError(f"Incorrect solution for {name}")

    a = matrix("[[1,1],[2,2]]")
    if verify(a, matrix("[[2],[4]]"), matrix("[[2],[0]]"), 1):
        raise ValueError("Accepted a non-minimum-norm solution")
    if verify(a, matrix("[[1],[3]]"), matrix("[[0],[0]]"), 1):
        raise ValueError("Accepted a non-minimiser")
    # Real block form of [1, i] x = 1, with real parts before imaginary parts.
    block = matrix("[[1,0,0,-1],[0,1,1,0]]")
    x = matrix('[["1/2"],[0],[0],["-1/2"]]')
    if not verify(block, matrix("[[1],[0]]"), x, 2):
        raise ValueError("Invalid complex minimum-norm solution")

    # The binary64 inputs and cutoff here are all exactly representable.
    for exponent, expected in ((52, 1), (51, 1), (50, 2)):
        t = 2.0 ** -exponent
        cutoff = 2 * 2.0 ** -52
        retained = [s for s in (1.0, t) if s > cutoff]
        diagonal = [[Fraction(1), Fraction(0)], [Fraction(0), Fraction(t)]]
        if len(retained) != expected or rank(diagonal) != 2:
            raise ValueError(f"Incorrect diagonal rank at 2^-{exponent}")

    print(f"{len(rows)} exact solution certificates verified, two invalid solutions rejected")
    print("Complex block example and three diagonal rank controls passed")


if __name__ == "__main__":
    check()
