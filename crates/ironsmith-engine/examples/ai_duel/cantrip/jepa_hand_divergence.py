"""First differing actions in the replayed games and complementary votes on training forks."""

from collections import Counter
import json, sys
from pathlib import Path
import numpy as np
from jepa_frontier import check, load
from jepa_features import digest
from jepa_worlds import read
from jepa_symmetric_report import summarize, paired_interval


def first(a, b):
    check(a["seat"] == b["seat"] and a["seed"] == b["seed"], "unpaired seat")
    actions = [{r["index"]: r for r in g["changes"]} for g in (a, b)]

    def answer(m, i):
        return m[i]["choice"] if i in m else None

    x, y = actions
    i = next(
        (i for i in sorted(x.keys() | y.keys()) if answer(x, i) != answer(y, i)), None
    )
    if i is None:
        return None
    who = "both" if i in x and i in y else "history" if i in x else "uniform"
    p, q = [next((r for r in g["probes"] if r["index"] == i), None) for g in (a, b)]
    row = p or q
    check(row is not None, "missing action")
    for z, m in zip((p, q), actions):
        if z is None:
            check(i not in m, "missing forecast")
            continue
        check(
            z["observation"] == row["observation"]
            and z["choices"][0] == row["choices"][0]
            and z["turn"] == row["turn"]
            and z["ask"] == row["ask"],
            "different prompt",
        )
        chosen = answer(m, i) if i in m else row["choices"][0]
        check(z["chosen"] == chosen, "wrong decision")
    return dict(
        index=i,
        turn=row["turn"],
        ask=row["ask"],
        observation=row["observation"],
        overrode=who,
        menu=(
            "skipped"
            if p is None or q is None
            else "same" if p["choices"] == q["choices"] else "subset"
        ),
    )


def games(a, paths):
    folders = ("hand-dev", "resources-segments")
    h = load(a / "hand-dev/audit.json")
    paths.extend(["uniform-recheck/settings.json", "uniform-recheck/audit.json"])
    fresh = load(a / "uniform-recheck/audit.json")
    check(fresh["plan"] == digest(a / "uniform-recheck/settings.json"), "other run")
    u = fresh["audit"]
    contrast = h["contrasts"][0]
    check(
        contrast["control"] == u["config"]
        and all(d["native_replays"] == 95 and d["games"] == 96 for d in (h, u)),
        "native comparison required",
    )
    movements = []
    diff = []
    scores = np.zeros(2, int)
    for t in range(96):
        pair = [f"{folder}/{t//2:03}-{t%2}.json.gz" for folder in folders]
        paths.extend(pair)
        x, y = [read(a / f) for f in pair]
        check(
            x["seat"] == t % 2 and x["end"].get("error") == y["end"].get("error"),
            "unmatched seat or game failure",
        )
        wins = [int(g["end"].get("winner") == g["seat"]) for g in (x, y)]
        scores += wins
        gain = wins[0] - wins[1]
        diff.append(gain)
        step = first(x, y)
        if step is not None:
            movements.append(dict(deal=t // 2, seat=t % 2, gain=gain, **step))
        else:
            check(gain == 0, "outcome drift on identical prefix")
    check(
        scores.tolist() == [h["outcomes"]["wins"], u["outcomes"]["wins"]]
        and len(movements) == contrast["different_moves"]
        and diff.count(1) == contrast["gained"]
        and diff.count(-1) == contrast["lost"],
        "comparison mismatch",
    )
    c = {}
    for kind in ("uniform", "history", "both"):
        d = [r["gain"] for r in movements if r["overrode"] == kind]
        c[kind] = dict(
            games=len(d), history_gained=d.count(1), history_lost=d.count(-1)
        )
    return dict(
        first=c,
        menus=dict(Counter(r["menu"] for r in movements)),
        events=movements,
        wins=scores.tolist(),
        paired=contrast,
    )


def flexible(rows, p):
    y, group, deal = (p[k] for k in ("y", "group", "deal"))
    check(
        len(y) == 2388
        and len(set(group)) == 110
        and len(set(deal)) == 406
        and np.count_nonzero(y) == 201,
        "panel",
    )
    votes = {}
    for arm in ("history", "uniform"):
        entries = [r for r in rows if r["arm"] == arm]
        check(
            sorted(r["id"] for r in entries) == np.flatnonzero(y).tolist()
            and sum(r["eligible"] for r in entries) == 200,
            "incomplete panel",
        )
        accepted = np.zeros(len(y), bool)
        for r in entries:
            i = r["id"]
            check(
                all(p[k][i] == r[k] for k in ("seat", "turn", "deal")), "unaligned vote"
            )
            if r["eligible"]:
                accepted[i] = r["accept"]["symmetric"]
        votes[arm] = accepted
    h, u = votes.values()
    masks = dict(
        **votes, history_only=h & ~u, uniform_only=u & ~h, either=h | u, both=h & u
    )
    result = {k: summarize(v, y, deal) for k, v in masks.items()}
    for k in ("history_only", "uniform_only"):
        effect = masks[k] * y
        result[k].update(
            matchup95=paired_interval(effect, group, 9713),
            deal95=paired_interval(effect, deal, 9714),
        )
    return result


def run(a):
    paths = [f"{k}/audit.json" for k in ("hand-dev", "resources-segments")] + [
        "symmetric/votes/settings.json",
        "symmetric/result.json",
        "triage/predictions.npz",
        "v97/jepa_symmetric_report.py",
    ]
    observed = games(a, paths)
    source = load(a / "symmetric/result.json")
    check(
        source["votes"] == digest(a / "symmetric/votes/settings.json"), "changed votes"
    )
    rows = load(a / "symmetric/votes/settings.json")["rows"]
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as p:
        union = flexible(rows, p)
    for k in ("history", "uniform"):
        check(
            union[k] == source["samplers"][k]["methods"]["symmetric"], "wrong base arm"
        )
    result = dict(
        program=digest(__file__),
        tests=digest(Path(__file__).with_name("test_jepa_hand_divergence.py")),
        inputs={k: digest(a / k) for k in paths},
        development=observed,
        training=union,
        scope="Descriptive first departure only. Later actions can differ. The training interventions compare one alternate to v115 using a separate five-turn policy. Combining votes is exploratory. No full-game result for the union.",
    )
    path = a / "hand-divergence.json"
    if path.exists():
        check(load(path) == result, "changed audit")
    else:
        path.write_text(json.dumps(result, indent=2) + "\n")
    print(observed["first"], observed["menus"], union)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
