"""Resolve live expert disagreements using each proposal's own sampled v115 prospects."""

import sys
from pathlib import Path
from collections import Counter
import math
from jepa_search_vote import VERSIONS, BASE, FAMILY, compare
from jepa_frontier import check, load, digest
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
RULES = ("behind", "average", "deep", "ahead", "positive")


def evidence(move, probe):
    for k in ("index", "turn", "ask", "observation"):
        check(move[k] == probe[k], "different prompt")
    check(
        move["choice"] == probe["chosen"]
        and move["choice"] != move["base"]
        and probe["choices"][0] == move["base"]
        and len(probe["choices"]) == len(set(probe["choices"])),
        "different decision",
    )
    idx = probe["choices"].index(move["choice"])
    values = []
    seen = set()
    for t in probe["trials"]:
        if "values" not in t or len(t["values"]) != len(probe["choices"]):
            continue
        check(
            t["salt"] not in seen
            and all(math.isfinite(q) and 0 <= q <= 1 for q in t["values"]),
            "invalid trial",
        )
        seen.add(t["salt"])
        values.append((float(t["values"][0]), float(t["values"][idx])))
    return values


def admit(rule, samples):
    check(rule in RULES, "unknown risk policy")
    if len(samples) < 2 or not all(alt > original for original, alt in samples):
        return False
    z = [original for original, _ in samples]
    if rule == "behind":
        return max(z) < 0.5
    if rule == "average":
        return sum(z) / len(z) < 0.5
    if rule == "deep":
        return max(z) < 0.35
    if rule == "ahead":
        return min(z) > 0.5
    return True


def decide(rule, base, actions, samples):
    check(
        set(actions) <= set(VERSIONS)
        and actions
        and set(samples) == {k for k, v in actions.items() if v != base},
        "incorrect voters",
    )
    lead = next(iter(actions.values()))
    if lead != base:
        return lead
    targets = {}
    for k, v in actions.items():
        if v != base and admit(rule, samples[k]):
            targets.setdefault(v, set()).add(FAMILY[k])
    return max(targets, key=lambda v: len(targets[v])) if targets else base


def route(rule, streams):
    check(set(streams) == set(VERSIONS), "wrong experts")
    active = list(VERSIONS)
    log = []
    moves = []
    for i in sorted(set().union(*(s.keys() for s in streams.values()))):
        actions = {k: streams[k][i] for k in active if i in streams[k]}
        if not actions:
            continue
        one = next(iter(actions.values()))[0]
        check(
            all(
                all(m[f] == one[f] for f in ("base", "ask", "observation", "turn"))
                for m, _ in actions.values()
            ),
            "wrong root",
        )
        b = one["base"]
        choices = {k: actions[k][0]["choice"] if k in actions else b for k in active}
        q = {k: v for k, (_, v) in actions.items()}
        chosen = decide(rule, b, choices, q)
        if len(set(choices.values())) > 1:
            log.append(
                dict(
                    index=i,
                    base=b,
                    actions=choices,
                    trials=q,
                    move=chosen,
                    turn=one["turn"],
                    ask=one["ask"],
                )
            )
        active = [k for k in active if choices[k] == chosen]
        check(bool(active), "no live expert")
        if chosen != b:
            moves.append((i, chosen))
    seq = lambda k: [(i, r[0]["choice"]) for i, r in streams[k].items()]
    check(all(moves == seq(k) for k in active), "wrong final trajectory")
    return dict(player=active[0], events=log, changed=moves != seq(BASE))


def register(a):
    src = a / "search-vote"
    ref = load(src / "settings.json")
    check(
        ref["order"] == list(VERSIONS)
        and ref["family"] == FAMILY
        and ref["source"]["jepa_search_vote.py"]
        == digest(a / "v137/jepa_search_vote.py"),
        "wrong voters",
    )
    check(
        load(src / "comparison/settings.json")["plan"] == digest(src / "settings.json"),
        "missing first comparison",
    )
    check(all(digest(a / k) == v for k, v in ref["inputs"].items()), "changed records")
    out = a / "search-risk"
    manifest(
        out,
        dict(
            plan=digest(src / "settings.json"),
            prior=digest(src / "comparison/settings.json"),
            source={
                k: digest(HERE / k)
                for k in ("jepa_search_risk.py", "test_jepa_search_risk.py")
            },
            rules=list(RULES),
            method="Exploratory after comparing unfiltered votes. Preserve the first surviving expert's changes. When that expert follows the v115 action, consider other changes only if they improve on v115 in every scored trial, with at least two different salts. Take the move supported by the most qualifying families. Keep only matching experts. No game outcomes or later observations as inputs.",
            primary="Behind minus resources on the same 96 development games. Behind requires every estimate of the teacher action below 0.5. Count errors and draws as zero and resample by deal. The average, 0.35, ahead and positive variants are secondary.",
        ),
    )
    return out, ref


def paths(d):
    found = {}
    for m in d["changes"]:
        j = m["index"]
        ps = [p for p in d["probes"] if p["index"] == j and p["chosen"] == m["choice"]]
        check(len(ps) == 1 and j not in found, "ambiguous probe")
        found[j] = (m, evidence(m, ps[0]))
    return found


def run(a, out, ref):
    plan = digest(out / "settings.json")
    records = []
    for t in range(96):
        f = f"{t//2:03}-{t%2}.json.gz"
        streams = {k: paths(load(a / k / f)) for k in VERSIONS}
        records.append({r: route(r, streams) for r in RULES})
    manifest(out / "choices", dict(plan=plan, records=records))
    print("Locked", digest(out / "choices/settings.json"), flush=True)
    prev = load(a / "search-vote/comparison/settings.json")["rows"]
    result = {}
    for rule in RULES:
        votes = [r[rule] for r in records]
        scores = [v["wins"][d["player"]] for v, d in zip(prev, votes, strict=True)]
        result[rule] = dict(
            **compare(scores, [x["wins"][BASE] for x in prev]),
            changed=sum(v["changed"] for v in votes),
            errors=sum(v["player"] in q["errors"] for v, q in zip(votes, prev)),
            selected=dict(Counter(v["player"] for v in votes)),
        )
    manifest(
        out / "comparison",
        dict(plan=plan, choices=digest(out / "choices/settings.json"), result=result),
    )
    print(result, flush=True)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    out, ref = register(a)
    print("Registered", digest(out / "settings.json"), flush=True)
    if "--register-only" not in sys.argv:
        run(a, out, ref)
