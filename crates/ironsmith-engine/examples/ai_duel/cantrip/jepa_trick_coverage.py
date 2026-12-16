"""Check trigger coverage against recorded public menus without using win labels."""

from collections import Counter
import json, sys
from pathlib import Path
import numpy as np
from jepa_features import digest, unpack, BATTLE, STACK, CAST
from jepa_hand_context import HAND
from jepa_frontier import check, load
from jepa_worlds import read, fingerprint
from jepa_trick_line import first, purpose, cards
from jepa_trick_training import select


def visible(row):
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    k, c, v, p, names = (d[key][0] for key in ("kind", "cats", "nums", "ptrs", "card"))
    check(
        raw[0] == 4 and not raw[5] and v[1:3, 18].argmax() == row["actor"], "other seat"
    )
    objects = k == 3
    hand = objects & (c[:, 0] == HAND) & (c[:, 1] == 1)
    field = objects & (c[:, 0] == BATTLE) & (c[:, 2] == 1) & (v[:, 5] > 0)
    stack = objects & (c[:, 0] == STACK)
    choice = raw[3] + row["base"]
    card = int(names[p[choice, 0]]) if p[choice, 0] != 255 else 0
    return dict(
        hand=Counter(int(i) for i in names[hand]),
        stack=Counter(int(i) for i in names[stack]),
        phase=int(c[0, 3]),
        own=bool(v[1:3, 18] @ v[1:3, 19]),
        ready=int((field & (v[:, 76] == 0) & (v[:, 77] == 0)).sum()),
        combat=int((field & ((v[:, 80] > 0) | (v[:, 82] > 0))).sum()),
        cast=card if c[choice, 8] == CAST else 0,
    )


def observed(rows, change):
    i, s = change["index"], change["seat"]
    row = rows[i]
    check(
        row["actor"] == s
        and row["ask"] == "Priority"
        and row["base"] == change["base"]
        and fingerprint(row) == change["observation"],
        "unpaired first decision",
    )
    start = visible(row)
    card = start["cast"]
    check(
        card and purpose(cards()[card]) == change["kind"] and not start["stack"],
        "wrong trigger",
    )
    count = start["hand"][card]
    later = next(
        (
            j
            for j in range(i + 1, len(rows))
            if rows[j]["actor"] == s
            and rows[j]["ask"] == "Priority"
            and rows[j]["turn"] == row["turn"]
        ),
        None,
    )
    tag = "no_next_priority"
    if not count:
        tag = "outside_hand"
    elif later is not None:
        other = visible(rows[later])
        if other["hand"][card] < count:
            tag = "fewer"
        elif other["hand"][card] > count:
            tag = "more"
        else:
            tag = "same"
    return dict(
        card=card,
        phase=start["phase"],
        own=start["own"],
        ready=start["ready"],
        combat=start["combat"],
        copies=count,
        next=later,
        status=tag,
    )


def run(a):
    folder, tasks, decks = select(a)
    training = load(folder / "cases/settings.json")
    check(training["source"] == digest(folder / "settings.json"), "wrong cases")
    paths = [
        "trick-training/cases/settings.json",
        "trick-training/settings.json",
        "dev/settings.json",
        "resources-segments/settings.json",
        "v90/jepa_hand_context.py",
    ]
    rows = []
    for i, j in tasks.items():
        archive = read(a / f"card-games-0/{i:04}.json.gz")
        for case in training["cases"]:
            if case["job"] != i:
                continue
            g = archive[case["position"]]
            check(g["seed"] == case["seed"] and g["pair"] == j["pair"], "wrong deal")
            r = g["rows"]
            check(first(r, case["seat"]) == case["first"], "earlier qualifying move")
            rows.append(
                dict(
                    job=i,
                    seed=g["seed"],
                    seat=case["seat"],
                    kind=case["first"]["kind"],
                    **observed(r, case["first"]),
                )
            )
    check(len(rows) == 79, "missing triggers")
    panel = load(a / "dev/settings.json")
    check(
        panel["split"] == "development"
        and len(panel["games"]) == 48
        and all(g["file"] == "train.json" for g in panel["games"]),
        "wrong split",
    )
    reach = []
    for i, g in enumerate(panel["games"]):
        filename = f"dev/{i:03}.json.gz"
        paths.append(filename)
        data = read(a / filename)
        check(g == data["game"], "wrong schedule")
        for seat in (0, 1):
            deck = g["pair"][seat ^ (g["seed"] & 1)]
            move = first(data["rows"], seat)
            if not move:
                continue
            f = f"resources-segments/{i:03}-{seat}.json.gz"
            paths.append(f)
            control = read(a / f)
            check(
                control["seed"] == g["seed"] and control["seat"] == seat,
                "wrong control",
            )
            first_move = next(iter(control["changes"]), None)
            if first_move and first_move["index"] < move["index"]:
                control_status = "earlier_fork"
            elif first_move and first_move["index"] == move["index"]:
                check(
                    first_move["observation"] == move["observation"], "changed prefix"
                )
                control_status = (
                    "same" if first_move["choice"] == move["choice"] else "other"
                )
            else:
                control_status = "retained_teacher"
            reach.append(
                dict(
                    game=i,
                    seat=seat,
                    deck=deck,
                    control=control_status,
                    change=move,
                    trace=observed(data["rows"], move),
                )
            )
    summary = dict(
        cards=dict(Counter(t["status"] for t in rows)),
        own=int(sum(t["own"] for t in rows)),
        during_combat=sum(t["combat"] > 0 for t in rows),
        no_ready=sum(t["ready"] == 0 for t in rows),
        phases=dict(Counter(str(t["phase"]) for t in rows)),
        development=dict(Counter(r["control"] for r in reach)),
    )
    result = dict(
        program=digest(__file__),
        inputs={k: digest(a / k) for k in paths},
        summary=summary,
        training=rows,
        development=reach,
        scope="Frequency only. The number of named copies at the next own priority prompt in the same turn can change for several reasons. It cannot prove a spell resolved. Earlier forks are incomparable after divergence.",
    )
    p = a / "trick-coverage.json"
    if p.exists():
        check(load(p) == result, "changed coverage")
    else:
        p.write_text(json.dumps(result, indent=2) + "\n")
    print(summary)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
