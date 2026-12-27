"""Bounded presentation of Host v1 observations. The host owns all verdicts."""
import re
from fractions import Fraction


FINDINGS = {
    "records": "Recorded outcomes", "entailed": "Entailed", "refuted": "Refuted",
    "open": "Open", "empty": "No admissible cases", "derived": "Derived",
    "supports": "Minimal supports", "partial": "Partial search",
}

VERDICTS = {
    "identical": "Identical evidence", "different": "Different evidence",
    "inconclusive": "Inconclusive", "incomparable": "Incomparable",
}


def unit_name(kind):
    return " ".join(f["unit"] + (f"^{f['power']}" if f["power"] != 1 else "")
                    for f in kind.get("basis", ()))


def short_units(signature):
    """Only abbreviate when each label identifies a unique unit here."""
    names = {}
    for role in ("inputs", "outputs"):
        for kind in signature.get(role, {}).values():
            full = unit_name(kind)
            short = re.sub(r"(?:\w+\.)+", "", full)
            names.setdefault(short, set()).add(full)
    return {full: short if len(group) == 1 else full
            for short, group in names.items() for full in group}


def quantity(value, kind):
    """Use exact decimal scaling for declared quantities. Never round a ratio."""
    if value is None:
        return "—"
    if "bool" in value:
        return str(value["bool"]).lower()
    number = Fraction(value["int"]) if "int" in value else Fraction(*value["ratio"])
    scale = kind.get("scale")
    if scale is None or abs(scale) > 38:
        return f"{number} storage units" if kind.get("basis") else str(number)
    number /= Fraction(10) ** scale
    # Finite decimals only. A repeating fraction is the exact display value.
    for digits in range(max(0, scale), 39):
        shifted = number * 10**digits
        if shifted.denominator == 1:
            raw = str(abs(shifted.numerator)).zfill(digits + 1)
            decimal = raw[:-digits] + "." + raw[-digits:] if digits else raw
            return ("-" if number < 0 else "") + decimal
    return str(number)


def cell(value):
    kind, v = next(iter(value.items()))
    if kind == "Ratio":
        return str(Fraction(v["numerator"], v["denominator"]))
    if isinstance(v, dict):
        if "units" in v:
            return f"{v['units']} {kind.lower()} · asset {v.get('asset', '—')}"
        if "minor" in v:
            return f"{v['minor']} minor units · unit {v['unit']}"
        return kind
    return str(v).lower() if isinstance(v, bool) else str(v)


def effect(record):
    if not record:
        return "No record"
    if "market" in record:
        decision = record["market"]["decision"]
        if isinstance(decision, dict):
            key, body = next(iter(decision.items()))
            if key == "Order":
                return f"Order {body['quantity']} @ {body['limit']} · {body['refusal'] or 'accepted'}"
            return key
        return str(decision)
    outcome = record["outcome"]
    if isinstance(outcome, str):
        return outcome
    key, v = next(iter(outcome.items()))
    if key == "Record":
        return f"Recorded {cell(v)}"
    if key in ("Write", "Published"):
        return f"{key} #{v[0]} · {cell(v[1])}"
    if key == "Payment":
        status = "accepted" if v["accepted"] else "refused"
        return f"Payment {v['from']} → {v['to']} · {v['amount']} · {status}"
    if key in ("Rate", "Intensity", "Jump"):
        return f"{key} #{v[0]} · {v[1]}"
    if key == "Crossing":
        return f"Threshold crossing #{v}"
    return key


def diagnostics(items):
    for issue in items or ():
        site = issue.get("site") or {}
        line = site.get("range", {}).get("start", {}).get("line")
        heading = f"{issue.get('level','error').title()}  {issue['code']}"
        yield "section", heading
        if line is not None:
            yield "location", site
        yield "body", issue.get("message", "The host rejected this request.")


def trial(left, right, signature, units, compare=False):
    for role in ("outputs", "inputs"):
        a = (left or {}).get(role, {})
        b = (right or {}).get(role, {})
        for key in dict.fromkeys((*a, *b)):
            if role == "inputs" and not compare and not right:
                continue
            if (compare or role == "inputs") and a.get(key) == b.get(key):
                continue
            kind = signature.get(role, {}).get(key, {})
            value = quantity(a.get(key), kind)
            if right or compare:
                value += "  →  " + quantity(b.get(key), kind)
            unit = units.get(unit_name(kind), unit_name(kind))
            yield "field", f"{key}\t{value}  {unit}".rstrip()


def proof(evidence, offset):
    if "proofs" in evidence:
        yield "section", f"Minimal supports   ·   {evidence['count']}"
        for index, support in enumerate(evidence["proofs"], offset):
            yield "ordinal", ("Support", index + 1)
            labels = [evidence["candidates"][i] for i, _ in support["removals"]]
            yield "body", f"Support {index + 1}    " + (" + ".join(labels) or "No additional conditions")
            yield "hint", f"Consistency witness · case {support['consistency'] + 1}"
            for i, case in support["removals"]:
                yield "field", f"Without {evidence['candidates'][i]}\tcase {case + 1}"
    if "steps" in evidence:
        names = {v: k for k, v in evidence["inputs"].items()}

        def operand(term):
            if "input" in term:
                return names.get(term["input"], f"input #{term['input']}")
            return f"expression #{term['expression']}"

        state = "Complete" if evidence["complete"] else "Open"
        yield "section", f"{state} derivation   ·   {evidence['count']} steps"
        yield "hint", "Bounds use storage units. Step numbers start at zero."
        for i, step in enumerate(evidence["steps"], offset):
            yield "ordinal", ("Step", i)
            rule = step["rule"]
            lhs = step.get("source") or operand(step["operand"])
            if "literal" in step:
                lhs = quantity(step["literal"], {})
            bound = str(Fraction(*step["offset"]))
            factor = Fraction(*step["coefficient"])
            if factor:
                bound += f" + {names.get(evidence['parameter'], 'parameter')} × {factor}"
            if rule == "input":
                description = "Solution" if evidence["complete"] else "Input"
            elif "guard" in rule:
                description = f"If {operand(rule['guard'])} → #{rule['then']} else #{rule['else']}"
            elif "equivalent" in rule:
                description = f"Equivalent to #{rule['equivalent']}"
            elif "open" in rule:
                description = "Open · " + rule["open"].replace("_", " ")
            elif "known" in rule:
                description = str(rule["known"]).lower()
            else:
                op, pair = next(iter(rule.items()))
                description = f"{op.title()}  #{pair[0]}, #{pair[1]}"
            yield "body", f"[{i}]  {lhs} {step['relation']} {bound}   ·   {description}"


def study(result, detailed=False):
    context = result.get("context", {})
    signature = context.get("signature", {})
    units = {} if detailed else short_units(signature)
    yield "title", result["name"]
    yield "finding", FINDINGS[result["finding"]]
    count = result["case_count"]
    label = "case" if count == 1 else "cases"
    yield "hint", f"{count} {label}   ·   {result['excluded']} excluded"
    if context.get("target"):
        yield "body", context["target"].strip()
    for condition in context.get("conditions", ()):
        yield "body", "Given   " + condition.strip()
    if result["finding"] in ("derived", "supports", "entailed"):
        yield "hint", "Conditional on successful evaluation and active contracts."
    if result["finding"] in ("partial", "open"):
        yield "hint", "The evidence is incomplete. Inspect the diagnostics before drawing a conclusion."
    yield from proof(result["evidence"] or {}, result["offset"])
    cases = result["cases"]
    if not detailed and result["finding"] in ("supports", "partial"):
        yield "hint", "Open Evidence to inspect the witness cases."
        cases = []
    for i, case in enumerate(cases, result["offset"]):
        label = "Counterexample" if result["finding"] == "refuted" else "Case"
        yield "ordinal", (label, i + 1)
        yield "section", f"{label} {i + 1}" + ("   ·   baseline → treatment" if case["treatment"] else "")
        yield from trial(case["baseline"], case["treatment"], signature, units)
        if i == 0:
            yield from diagnostics(result["diagnostics"])
        if detailed:
            yield "hint", "Baseline inputs"
            for name, value in case["baseline"]["inputs"].items():
                kind = signature.get("inputs", {}).get(name, {})
                yield "field", f"{name}\t{quantity(value, kind)}  {unit_name(kind)}".rstrip()
    if not cases or result["offset"]:
        yield from diagnostics(result["diagnostics"])
    if detailed:
        for name, premise in context.get("premises", {}).items():
            yield "section", f"{name}   ·   revision {premise['revision']}"
            yield "body", (premise.get("source") or "").strip()



def comparison(result):
    c = result["comparison"]
    yield "title", result["name"]
    yield "finding", VERDICTS[c["verdict"]]
    yield "hint", f"Revision {result['left']} → {result['right']}   ·   {result['steps']} steps allowed"
    yield "section", "Study revisions"
    yield "field", f"Finding\t{FINDINGS[c['left']]} → {FINDINGS[c['right']]}"
    yield "field", f"Cases\t{c['left_cases']} → {c['right_cases']}"
    yield "field", f"Excluded\t{c['left_excluded']} → {c['right_excluded']}"
    yield "field", f"Changed cases\t{c['changed']}"
    if c["has_evidence"]:
        yield "field", "Proof evidence\t" + ("Same" if c["same_evidence"] else "Different")
    for key in ("target", "signature", "premises", "conditions"):
        if c["left_context"].get(key) != c["right_context"].get(key):
            yield "body", key.title() + " changed"
    if c["verdict"] == "incomparable":
        yield "hint", "The questions or types differ. Compare the declarations before interpreting any values."
    elif c["first"]:
        first = c["first"]
        yield "section", f"First changed case {first['index'] + 1}"
        yield "hint", "Cases are matched by position."
        signature = c["left_context"]["signature"]
        for arm in ("baseline", "treatment"):
            a, b = [(first[side] or {}).get(arm) for side in ("left", "right")]
            if a != b:
                yield "body", arm.title()
                yield from trial(a, b, signature, short_units(signature), compare=True)
    for side in ("left", "right"):
        if c[side + "_diagnostics"]:
            yield "section", f"Revision {result[side]}"
            yield from diagnostics(c[side + "_diagnostics"])


def simulation(result):
    status = result["status"]
    yield "title", f"Simulation   ·   revision {result['target']['revision']}"
    yield "hint", f"Tick {status['tick']}   ·   {status['records']} records   ·   {status['pending']} pending"
    first = result["first"]
    if not status["records"]:
        yield "hint", ("No activity recorded in this interval." if result["trace_enabled"]
                       else "Trace recording is disabled for this job.")
    if result["target"] == result["baseline"]:
        yield "finding", "Baseline recorded"
        if status["records"]:
            yield "body", "Select a record to explain it. Apply a declaration and simulate again to compare."
    elif first:
        yield "finding", f"First divergence at record #{first['index']}"
        yield "section", f"Baseline   ·   revision {result['baseline']['revision']}"
        yield "body", effect(first["left"])
        yield "section", f"Current   ·   revision {result['target']['revision']}"
        yield "body", effect(first["right"])
    elif not status["records"]:
        yield "finding", "Final summaries match" if result["same_summary"] else "Final summaries differ"
    elif result["same_summary"]:
        yield "finding", "Retained trace and final summary match"
    else:
        yield "finding", "Retained trace matches, final summaries differ"
    yield from diagnostics(status.get("diagnostics"))


def record(index, observation, explanation=None):
    at = observation["at"]
    yield "title", f"Record #{index}"
    yield "hint", f"Tick {at['tick']}   ·   batch {at['batch']}"
    yield "finding", effect(observation)
    if not explanation:
        yield "body", "Choose Explain record to inspect the committed evidence."
        return
    yield "field", f"Route\t{explanation['route']}"
    if "activation" not in explanation:
        yield "body", "This record has no replayed model call."
        return
    yield "section", explanation["definition"].split("/")[-1]
    yield "hint", f"Replay verified through record #{explanation['verified_through']}"
    activation = explanation["activation"]
    for i, value in enumerate(activation["outputs"]):
        labels = explanation["binding"]["outputs"]
        name = labels[i] if len(labels) == len(activation["outputs"]) else f"Output cell #{i}"
        yield "field", f"{name}\t{cell(value)}"
    yield "section", "Inputs"
    for port in explanation["layout"]:
        start = port["first"]
        values = activation["inputs"][start:start + min(port["width"], 16)]
        suffix = " …" if port["width"] > 16 else ""
        yield "field", port["name"] + "\t" + ", ".join(map(cell, values)) + suffix
    if explanation["referenced_premises"]:
        yield "section", "Referenced premises"
        for key in explanation["referenced_premises"]:
            yield "body", key.split("/")[-1]
