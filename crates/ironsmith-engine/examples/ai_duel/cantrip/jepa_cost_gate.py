"""Select an already proposed cast's payment using only the actor's current resources."""

import json, re, sys
from collections import Counter
from pathlib import Path

import numpy as np
from jepa_cost_choices import candidate, cost as relevant, ordered
from jepa_cost_replay import win
from jepa_curve import affordable, cost, land, mana
from jepa_features import BATTLE, digest, unpack
from jepa_frontier import check, load
from jepa_worlds import manifest, read

HERE = Path(__file__).resolve().parent
SEED = 261224
COLORS = "WUBRGC"


def payment(symbols, sources, life):
    """Only change the announcement if the colored route appears blocked."""
    pips = [s for s in symbols if re.fullmatch("[WUBRG]/P", s)]
    if len(pips) != 1 or any(s != pips[0] and not s.isdigit() for s in symbols):
        return "unsupported"
    if life <= 2:
        return "life"
    ordinary = [s for s in symbols if s.isdigit()]
    if not affordable(ordinary, sources):
        return "generic"
    if affordable([*ordinary, pips[0][0]], sources):
        return "mana"
    return "switch"


def inventory(d, seat, texts):
    k, c, v, ids = (d[key][0] for key in ("kind", "cats", "nums", "card"))
    check(v[1 + seat, 18] == 1 and v[2 - seat, 18] == 0, "wrong seat")
    # W U B R G C, stored in eighths. Only two pips are needed for this panel.
    pool = [
        frozenset(color)
        for color, n in zip(COLORS, v[1 + seat, 6:12], strict=True)
        for _ in range(min(2, round(float(n) * 8)))
    ]
    field = (k == 3) & (c[:, 0] == BATTLE) & (c[:, 2] == 1) & (v[:, 76] == 0)
    sources = list(pool)
    for i in np.flatnonzero(field):
        if v[i, 5] and v[i, 77]:
            continue
        text = texts[ids[i]]
        if land(text) or "Add " in text:
            sources.append(mana(text))
    return sources


def decision(previous, current, texts, ids):
    for r in (previous, current):
        check(
            not set(r)
            & {
                "seed",
                "truth",
                "winner",
                "outcome",
                "end",
                "sampled_opponent",
                "label",
            },
            "hidden or future data",
        )
    seat = previous["actor"]
    c = candidate([previous, current], 0, seat, ids)
    if not c or c["base"] != 0:
        return None
    d = unpack([bytes.fromhex(previous["x"])])
    sources = inventory(d, seat, texts)
    life = current["life"][seat]
    tag = payment(cost(texts[c["card"]]), sources, life)
    return dict(
        cast=c["cast"],
        mode=c["mode"],
        card=c["card"],
        life=life,
        sources=sorted("".join(sorted(s)) for s in sources),
        reason=tag,
        choice=int(tag == "switch"),
    )


def freeze(a):
    cases_file = a / "cost-choices/cases/settings.json"
    cases = load(cases_file)
    parent = a / "cost-replay/settings.json"
    panel = cases["selected"]
    check(
        len(panel) == 44
        and len(cases["cases"]) == 156
        and ordered(cases["cases"]) == panel
        and load(parent)["cases"] == digest(cases_file),
        "wrong cases",
    )
    cfg = load(a / "cost-choices/settings.json")
    check(
        cases["plan"] == digest(a / "cost-choices/settings.json")
        and all(digest(k) == v for k, v in cfg["native"].items()),
        "changed inputs",
    )
    names = [""] + load(Path("names.json"))
    db = load(Path("texts.json"))
    texts = [db.get(name, "") for name in names]
    ids = {i for i, text in enumerate(texts) if relevant(text)}
    out = a / "cost-gate"
    manifest(
        out,
        dict(
            source=digest(parent),
            cases=digest(cases_file),
            code={
                k: digest(HERE / k)
                for k in ("jepa_cost_gate.py", "test_jepa_cost_gate.py")
            },
            dependencies={
                k: digest(a / k)
                for k in (
                    "v90/jepa_curve.py",
                    "v90/jepa_features.py",
                    "v121/jepa_cost_choices.py",
                    "v122/jepa_cost_replay.py",
                )
            },
            policy="At one two-option prompt immediately after a Phyrexian cast, change zero to one only above two life when the ordinary pips look payable but the colored route does not. Estimate untapped sources and floating mana on the acting seat. One source per permanent. Fetch lands can supply any color.",
            scope="Training only. Designed after four short paired observations. Register votes before reading full outcomes. No new search. Cannot establish legality from card text alone.",
            primary="Conditional minus unchanged win credit over 44 interventions, including abstentions. Also compare unconditional switching. Errors score zero. Resample whole matchups 10000 times.",
            seed=SEED,
        ),
    )
    last = None
    votes = []
    counts = Counter()
    for c in cases["cases"]:
        if c["job"] != last:
            last = c["job"]
            k = f"card-games-0/{last:04}.json.gz"
            check(cfg["source"][k] == digest(a / k), "wrong prefix file")
            games = read(a / k)
        g = games[c["position"]]
        check(g["seed"] == c["seed"] and g["pair"] == c["pair"], "wrong trajectory")
        i = c["index"]
        vote = decision(g["rows"][i - 1], g["rows"][i], texts, ids)
        check(
            vote and all(vote[k] == c[k] for k in ("cast", "mode", "card")),
            "wrong decision",
        )
        counts[names[c["card"]], vote["reason"]] += 1
        votes.append(vote)
    selected = [votes[cases["cases"].index(c)] for c in panel]
    manifest(
        out / "votes",
        dict(plan=digest(out / "settings.json"), votes=votes, selected=selected),
    )
    print("all", dict(counts))
    print("sample", Counter((names[v["card"]], v["reason"]) for v in selected))
    return out, panel, selected


def compare(rows, votes):
    check(len(rows) == len(votes) and len(rows) > 0, "missing votes")
    y = np.array(
        [[win(r["case"], r[k]) for k in ("original", "alternate")] for r in rows]
    )
    gate = np.array([v["choice"] for v in votes])
    check(np.isin(gate, [0, 1]).all(), "unknown action")
    _, ids = np.unique([r["case"]["job"] for r in rows], return_inverse=True)
    n = np.bincount(ids)
    b = np.random.default_rng(SEED).integers(len(n), size=(10000, len(n)))

    def pair(x, z):
        delta = x - z
        totals = np.bincount(ids, weights=delta)
        dist = totals[b].sum(1) / n[b].sum(1)
        return dict(
            gain=int((delta > 0).sum()),
            loss=int((delta < 0).sum()),
            mean=float(delta.mean()),
            interval95=np.quantile(dist, [0.025, 0.975]).tolist(),
        )

    base, always = y.T
    conditional = y[np.arange(len(y)), gate]
    return dict(
        interventions=len(rows),
        matchups=len(n),
        changes=int(gate.sum()),
        wins=dict(
            original=int(base.sum()),
            gated=int(conditional.sum()),
            alternate=int(always.sum()),
        ),
        errors=sum(
            "error" in r[("original", "alternate")[v["choice"]]]["end"]
            for r, v in zip(rows, votes, strict=True)
        ),
        against_original=pair(conditional, base),
        against_alternate=pair(conditional, always),
    )


def report(a, out, panel, votes):
    root = a / "cost-replay"
    p = root / "result.json"
    source = load(p)
    check(
        source["plan"] == digest(root / "settings.json")
        and len(source["files"]) == len(panel) == 44,
        "incomplete experiment",
    )
    rows = []
    for i, c in enumerate(panel):
        f = root / f"{i:03}.json.gz"
        check(digest(f) == source["files"][f.name], "trajectory changed")
        r = read(f)
        check(
            r["case"] == c
            and r["plan"] == source["plan"]
            and (r["replayed"] or win(c, r["original"]) == win(c, r["alternate"])),
            "unaudited result",
        )
        rows.append(r)
    result = compare(rows, votes)
    check(
        all(result["wins"][k] == v for k, v in source["summary"]["wins"].items()),
        "reference mismatch",
    )
    manifest(
        out / "comparison",
        dict(
            votes=digest(out / "votes/settings.json"),
            reference=digest(p),
            result=result,
        ),
    )
    print(result)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    frozen = freeze(a)
    if "--report" in sys.argv:
        report(a, *frozen)
