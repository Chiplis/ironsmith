"""Rank changed decisions by the separation of their predicted future embeddings."""

import json, random, sys
from collections import defaultdict
from pathlib import Path

import torch
from torch.nn import functional as F
from jepa_card_player import CardPlayer, visible
from jepa_campaign import settings
from jepa_features import digest
from jepa_reach import candidates
from jepa_worlds import fingerprint, manifest, read
from jepa_frontier import check, load

NAME = "cards-medium-38x25-w1"
COUNT = 3
ARMS = ("distance", "value", "uniform")


def public(row):
    check(
        not {
            "seed",
            "truth",
            "end",
            "winner",
            "pair",
            "sampled_opponent",
            "outcome",
            "label",
        }.intersection(row),
        "privileged input",
    )
    check(row["actor"] in (0, 1) and row.get("node", 0) == 0, "incorrect perspective")
    return {k: row[k] for k in ("actor", "turn", "base", "ask", "x")}


@torch.inference_mode()
def forecast(net, seat, examples):
    """One shared encoding per visible menu. Compare both horizons to the teacher."""
    check(bool(examples), "no menus")
    index = {}
    slots = []
    ids = []
    for row, other in examples:
        r = public(row)
        raw = bytes.fromhex(r["x"])
        base = r["base"]
        check(
            r["actor"] == seat
            and raw[0] == 4
            and not raw[5]
            and 0 <= base < raw[4]
            and 0 <= other < raw[4]
            and base != other,
            "invalid choice",
        )
        ids.append(index.setdefault(raw, len(index)))
        slots.append([raw[3] + base, raw[3] + other])
    tokens, z = net.encoder(visible(list(index), seat))
    act = net.select(tokens[ids], torch.tensor(slots))
    forecasts = []
    for h in (0, 1):
        future, q = net.forecast(
            z[ids, None].expand_as(act), act, torch.full((len(ids), 1), h)
        )
        gap = (1 - F.cosine_similarity(future[:, 0], future[:, 1], dim=1)).clamp(0, 2)
        values = q.sigmoid()
        forecasts.append(torch.stack([gap, values[:, 1] - values[:, 0]], dim=1))
    result = torch.stack(forecasts).mean(0)
    check(bool(torch.isfinite(result).all()), "invalid score")
    return [dict(distance=d, value=q) for d, q in result.tolist()]


def rank(scores, observations):
    check(
        len(scores) == len(observations)
        and all(set(s) == {"distance", "value"} for s in scores),
        "unexpected ranking inputs",
    )
    order = list(range(len(scores)))
    random.Random("paired-change-v1:" + "/".join(observations)).shuffle(order)
    return {
        k: sorted(order, key=lambda i: -scores[i][k]) if k != "uniform" else order
        for k in ARMS
    }


def weights(a):
    f = a / NAME / "model.pt"
    check(
        digest(f) == load(f.parent / "result.json")["sha256"]
        and load(f.parent / "settings.json")["weight"] == 1,
        "wrong model",
    )
    return f


def prepare(a):
    plan = settings("development")
    check(
        plan == load(a / "dev/settings.json")
        and load(a / "reach/settings.json")["deals"] == digest(a / "dev/settings.json"),
        "development only",
    )
    check(
        load(a / "reach/settings.json")["actor"] == digest("actor"),
        "changed replay engine",
    )
    w = weights(a)
    out = a / "distance"
    manifest(
        out,
        dict(
            schedule=digest(a / "dev/settings.json"),
            checkpoint=digest(w),
            run=NAME,
            examples=digest(a / "reach/effects.csv"),
            program=digest(__file__),
            count=COUNT,
            arms=list(ARMS),
            rule="All 25 reach deals, original candidate set per game. Rank by mean cosine distance or signed win difference over horizons one and three. Uniform control uses a fixed shuffle.",
        ),
    )
    net = CardPlayer(None, w).net
    names = ["unknown"] + load(Path("names.json"))
    groups = defaultdict(list)
    from jepa_frontier import table

    for row in table(a / "reach/effects.csv"):
        groups[int(row["game"])].append(int(row["trial"]))
    records = []
    for i, trials in sorted(groups.items()):
        g = plan["games"][i]
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(g == ref["game"], "wrong game")
        choices = candidates(ref, names)
        check(
            sorted(trials) == list(range(len(choices))) and len(choices) >= COUNT,
            "incomplete",
        )
        seat = choices[0]["seat"]
        examples = [(ref["rows"][c["index"]], c["move"]) for c in choices]
        scores = forecast(net, seat, examples)
        order = rank(scores, [fingerprint(r) for r, _ in examples])
        records.append(dict(deal=i, seat=seat, order=order, scores=scores))
    check(
        len(records) == 25 and sum(len(r["scores"]) for r in records) == 725,
        "wrong sample",
    )
    # Freeze the ranks before attaching outcomes. No winner is an input to rank or forecast.
    locked = out / "ranking.json"
    if locked.exists():
        check(load(locked) == records, "different rankings")
    else:
        locked.write_text(json.dumps(records, indent=2) + "\n")
    rows = []
    for item in records:
        i = item["deal"]
        g = plan["games"][i]
        choices = candidates(read(a / "dev" / f"{i:03}.json.gz"), names)
        for j, c in enumerate(choices):
            f = a / "reach" / f"{i:03}-{j:02}.json.gz"
            d = read(f)
            check(d["game"] == g and d["action"] == c, "mismatched action")
            rows.append(
                dict(
                    deal=i,
                    trial=j,
                    seat=c["seat"],
                    source=digest(f),
                    won=d["end"].get("winner") == c["seat"],
                    error="error" in d["end"],
                    ranks={k: v.index(j) + 1 for k, v in item["order"].items()},
                )
            )
    summary = {}
    for k in ARMS:
        subset = [r for r in rows if r["ranks"][k] <= COUNT]
        summary[k] = dict(
            selected=len(subset),
            errors=sum(r["error"] for r in subset),
            wins=sum(r["won"] for r in subset),
            deals=len({r["deal"] for r in subset if r["won"]}),
        )
    report = dict(ranking=digest(locked), summary=summary, rows=rows)
    dest = out / "result.json"
    if dest.exists():
        check(load(dest) == report, "changed comparison")
    else:
        temp = dest.with_suffix(".tmp")
        temp.write_text(json.dumps(report, indent=2) + "\n")
        temp.replace(dest)
    print(json.dumps(summary))


if __name__ == "__main__":
    torch.set_num_threads(1)
    prepare(Path(sys.argv[1]))
