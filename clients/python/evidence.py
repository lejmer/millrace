"""Bounded presentation of Host v1 observations. The host owns all verdicts."""
import re
from fractions import Fraction


FINDINGS = {
    "records": "ui-study-records", "entailed": "ui-entailed", "refuted": "ui-refuted",
    "open": "ui-open", "empty": "ui-empty", "derived": "studio-derived",
    "supports": "studio-supports", "partial": "ui-partial",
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


def cell(t, plan, value):
    kind, v = next(iter(value.items()))
    if kind == "Ratio":
        return str(Fraction(v["numerator"], v["denominator"]))
    if isinstance(v, dict):
        if "units" in v:
            return f"{v['units']} {kind.lower()} · asset {v.get('asset', '—')}"
        if "minor" in v:
            unit = v["unit"]
            if plan and 0 <= unit < len(plan.get("scales", ())):
                scale = plan["scales"][unit]
                if scale is not None:
                    amount = quantity({"int": v["minor"]}, {"scale": scale})
                    return f"{amount} {plan['units'][unit]}"
            return f"{v['minor']} {t['studio-storage']} · {t['ui-unit']} {unit}"
        return kind
    return str(v).lower() if isinstance(v, bool) else str(v)


def effect(t, plan, record):
    if not record:
        return t["studio-missing"]
    if "market" in record:
        decision = record["market"]["decision"]
        if isinstance(decision, dict):
            key, body = next(iter(decision.items()))
            if key == "Order":
                return (f"{t['ui-order']} {body['quantity']} · {t['ui-limit']} {body['limit']} "
                        f"{t['studio-storage']} · {body['refusal'] or t['ui-accepted']}")
            return key
        return str(decision)
    outcome = record["outcome"]
    if isinstance(outcome, str):
        return outcome
    key, v = next(iter(outcome.items()))
    if key == "Record":
        return f"{t['ui-recorded']} {cell(t, plan, v)}"
    if key in ("Write", "Published"):
        return f"{key} #{v[0]} · {cell(t, plan, v[1])}"
    if key == "Payment":
        status = t["ui-accepted"] if v["accepted"] else t["ui-rejected"]
        return f"{t['studio-payment']} {v['from']} → {v['to']} · {v['amount']} {t['studio-storage']} · {status}"
    if key in ("Rate", "Intensity", "Jump"):
        return f"{key} #{v[0]} · {v[1]}"
    if key == "Crossing":
        return f"Threshold crossing #{v}"
    return key


def diagnostics(t, items):
    for issue in items or ():
        site = issue.get("site") or {}
        line = site.get("range", {}).get("start", {}).get("line")
        level = issue.get("level", "error")
        heading = f"{t.get('studio-' + level, level.title())}  {issue['code']}"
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


def proof(t, evidence, offset):
    if "proofs" in evidence:
        yield "section", f"{t['studio-supports']}   ·   {evidence['count']}"
        for index, support in enumerate(evidence["proofs"], offset):
            yield "ordinal", (t["studio-support"], index + 1)
            labels = [evidence["candidates"][i] for i, _ in support["removals"]]
            yield "body", f"{t['studio-support']} {index + 1}    " + (" + ".join(labels) or t["studio-none"])
            yield "hint", f"{t['studio-witness']} · {t['ui-case'].lower()} {support['consistency'] + 1}"
            for i, case in support["removals"]:
                yield "field", f"{t['studio-without']} {evidence['candidates'][i]}\t{t['ui-case'].lower()} {case + 1}"
    if "steps" in evidence:
        names = {v: k for k, v in evidence["inputs"].items()}

        def operand(term):
            if "input" in term:
                return names.get(term["input"], f"input #{term['input']}")
            return f"expression #{term['expression']}"

        state = t["studio-proof" if evidence["complete"] else "studio-open-proof"]
        yield "section", f"{state}   ·   {t['ui-steps']} {evidence['count']}"
        yield "hint", t["studio-bounds"]
        for i, step in enumerate(evidence["steps"], offset):
            yield "ordinal", (t["studio-step"], i)
            rule = step["rule"]
            lhs = step.get("source") or operand(step["operand"])
            if "literal" in step:
                lhs = quantity(step["literal"], {})
            bound = str(Fraction(*step["offset"]))
            factor = Fraction(*step["coefficient"])
            if factor:
                bound += f" + {names.get(evidence['parameter'], 'parameter')} × {factor}"
            if rule == "input":
                description = t["studio-solution" if evidence["complete"] else "ui-input"]
            elif "guard" in rule:
                description = f"{t['studio-if']} {operand(rule['guard'])} → #{rule['then']} {t['studio-else']} #{rule['else']}"
            elif "equivalent" in rule:
                description = f"{t['studio-equivalent']} #{rule['equivalent']}"
            elif "open" in rule:
                description = "Open · " + rule["open"].replace("_", " ")
            elif "known" in rule:
                description = str(rule["known"]).lower()
            else:
                op, pair = next(iter(rule.items()))
                description = f"{op.title()}  #{pair[0]}, #{pair[1]}"
            yield "body", f"[{i}]  {lhs} {step['relation']} {bound}   ·   {description}"


def study(t, result, detailed=False):
    context = result.get("context", {})
    signature = context.get("signature", {})
    units = {} if detailed else short_units(signature)
    yield "title", result["name"]
    yield "finding", t[FINDINGS[result["finding"]]]
    count = result["case_count"]
    label = t["ui-case" if count == 1 else "ui-cases"].lower()
    yield "hint", f"{count} {label}   ·   {result['excluded']} {t['ui-excluded'].lower()}"
    if context.get("target"):
        yield "body", context["target"].strip()
    for condition in context.get("conditions", ()):
        yield "body", t["ui-given"] + "   " + condition.strip()
    if result["finding"] in ("derived", "supports", "entailed"):
        yield "hint", t["studio-conditions"]
    if result["finding"] in ("partial", "open"):
        yield "hint", t["studio-incomplete"]
    yield from proof(t, result["evidence"] or {}, result["offset"])
    cases = result["cases"]
    if not detailed and result["finding"] in ("supports", "partial"):
        yield "hint", t["studio-witnesses"]
        cases = []
    for i, case in enumerate(cases, result["offset"]):
        label = t["ui-counterexample"] if result["finding"] == "refuted" else t["ui-case"]
        yield "ordinal", (label, i + 1)
        yield "section", f"{label} {i + 1}" + (f"   ·   {t['ui-baseline'].lower()} → {t['ui-treatment'].lower()}" if case["treatment"] else "")
        yield from trial(case["baseline"], case["treatment"], signature, units)
        if i == 0:
            yield from diagnostics(t, result["diagnostics"])
        if detailed:
            yield "hint", t["ui-baseline-inputs"]
            for name, value in case["baseline"]["inputs"].items():
                kind = signature.get("inputs", {}).get(name, {})
                yield "field", f"{name}\t{quantity(value, kind)}  {unit_name(kind)}".rstrip()
    if not cases or result["offset"]:
        yield from diagnostics(t, result["diagnostics"])
    if detailed:
        for name, premise in context.get("premises", {}).items():
            yield "section", f"{name}   ·   {t['ui-revision'].lower()} {premise['revision']}"
            yield "body", (premise.get("source") or "").strip()



def comparison(t, result):
    c = result["comparison"]
    yield "title", result["name"]
    yield "finding", t["ui-" + c["verdict"]]
    yield "hint", f"{t['ui-revision']} {result['left']} → {result['right']}   ·   {result['steps']} {t['studio-allowed']}"
    yield "section", t["studio-revisions"]
    yield "field", f"{t['studio-finding']}\t{t[FINDINGS[c['left']]]} → {t[FINDINGS[c['right']]]}"
    yield "field", f"{t['ui-cases']}\t{c['left_cases']} → {c['right_cases']}"
    yield "field", f"{t['ui-excluded']}\t{c['left_excluded']} → {c['right_excluded']}"
    yield "field", f"{t['ui-changed']}\t{c['changed']}"
    if c["has_evidence"]:
        yield "field", t["ui-proof-evidence"] + "\t" + t["studio-same" if c["same_evidence"] else "ui-different"]
    for key in ("target", "signature", "premises", "conditions"):
        if c["left_context"].get(key) != c["right_context"].get(key):
            yield "body", t["studio-changed"] + " · " + key
    if c["verdict"] == "incomparable":
        yield "hint", t["studio-incompatible"]
    elif c["first"]:
        first = c["first"]
        yield "section", f"{t['ui-first-change']} {first['index'] + 1}"
        yield "hint", t["studio-position"]
        signature = c["left_context"]["signature"]
        for arm in ("baseline", "treatment"):
            a, b = [(first[side] or {}).get(arm) for side in ("left", "right")]
            if a != b:
                yield "body", t["ui-" + arm]
                yield from trial(a, b, signature, short_units(signature), compare=True)
    for side in ("left", "right"):
        if c[side + "_diagnostics"]:
            yield "section", f"{t['ui-revision']} {result[side]}"
            yield from diagnostics(t, c[side + "_diagnostics"])


def simulation(t, plan, result):
    status = result["status"]
    yield "title", f"{t['ui-simulation']}   ·   {t['ui-revision'].lower()} {result['target']['revision']}"
    yield "hint", f"{t['ui-tick']} {status['tick']}   ·   {status['records']} {t['ui-records'].lower()}   ·   {status['pending']} {t['ui-pending'].lower()}"
    first = result["first"]
    if not status["records"]:
        yield "hint", (t["studio-quiet"] if result["trace_enabled"]
                       else t["ui-no-trace"])
    if result["target"] == result["baseline"]:
        yield "finding", t["studio-baseline"]
        if status["records"]:
            yield "body", t["studio-select"]
    elif first:
        yield "finding", f"{t['studio-divergence']} #{first['index']}"
        yield "section", f"{t['ui-baseline']}   ·   {t['ui-revision'].lower()} {result['baseline']['revision']}"
        yield "body", effect(t, plan, first["left"])
        yield "section", f"{t['studio-current']}   ·   {t['ui-revision'].lower()} {result['target']['revision']}"
        yield "body", effect(t, plan, first["right"])
    elif not status["records"]:
        yield "finding", t["studio-matching"] if result["same_summary"] else t["studio-differ"]
    elif result["same_summary"]:
        yield "finding", t["studio-match-trace"]
    else:
        yield "finding", t["studio-differ-trace"]
    yield from diagnostics(t, status.get("diagnostics"))


def record(t, plan, index, observation, explanation=None):
    at = observation["at"]
    yield "title", f"{t['studio-record']} #{index}"
    yield "hint", f"{t['ui-tick']} {at['tick']}   ·   {t['ui-batch'].lower()} {at['batch']}"
    yield "finding", effect(t, plan, observation)
    if not explanation:
        yield "body", t["studio-details"]
        return
    yield "field", f"{t['ui-route']}\t{explanation['route']}"
    if "activation" not in explanation:
        yield "body", t["studio-no-call"]
        return
    yield "section", explanation["definition"].split("/")[-1]
    yield "hint", f"{t['studio-replay']} #{explanation['verified_through']}"
    activation = explanation["activation"]
    for i, value in enumerate(activation["outputs"]):
        labels = explanation["binding"]["outputs"]
        name = labels[i] if len(labels) == len(activation["outputs"]) else f"Output cell #{i}"
        yield "field", f"{name}\t{cell(t, plan, value)}"
    yield "section", t["ui-inputs"]
    for port in explanation["layout"]:
        start = port["first"]
        values = activation["inputs"][start:start + min(port["width"], 16)]
        suffix = " …" if port["width"] > 16 else ""
        yield "field", port["name"] + "\t" + ", ".join(cell(t, plan, v) for v in values) + suffix
    if explanation["referenced_premises"]:
        yield "section", t["studio-premises"]
        for key in explanation["referenced_premises"]:
            yield "body", key.split("/")[-1]
