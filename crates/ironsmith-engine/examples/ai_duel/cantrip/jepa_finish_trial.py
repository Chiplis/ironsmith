"""Detect a terminal two-choice plan from a development decision and play it out."""

import json, sys
from pathlib import Path
from jepa_finish import propose, follow
from jepa_worlds import Host, MODE, manifest, save, read, fingerprint, check_root
from jepa_match import Watch, partial
from jepa_advantage import describe
from jepa_campaign import settings
from jepa_frontier import check, load, digest


def duel(host, ref, seat, start, names):
    g = ref["game"]
    row = host.ask("start", g["seed"], 2)
    probes = []
    moves = []
    last = None
    index = 0
    selected = False
    while "x" in row:
        if index >= 1800:
            raise ValueError("prompt limit")
        if not moves:
            check_root(ref["rows"][index], row)
        move = row["base"]
        if last:
            other = follow(last, row)
            if other is not None:
                move = other
            last = None
        elif row["actor"] == seat and not selected and index >= start:
            p = propose(host, row)
            if p:
                probes.append(dict(index=index, **p))
                if p["pick"]:
                    move = p["pick"]["first"]
                    last = p if p["pick"]["second"] else None
                    selected = True
        if move != row["base"]:
            moves.append(
                dict(
                    index=index,
                    actor=seat,
                    base=row["base"],
                    choice=move,
                    ask=row["ask"],
                    turn=row["turn"],
                    observation=fingerprint(row),
                    teacher=describe(row, row["base"], names),
                    alternative=describe(row, move, names),
                )
            )
        row = host.ask("play", move)
        index += 1
    check("winner" in row, "incomplete game")
    return dict(
        seed=g["seed"], seat=seat, probes=probes, changes=moves, prompts=index, end=row
    )


def run(a):
    panel = settings("development")
    check(panel == load(a / "dev/settings.json"), "wrong panel")
    src = a / "reach/025-00.json.gz"
    case = read(src)
    g = panel["games"][25]
    check(case["game"] == g, "different game")
    seat = case["action"]["seat"]
    ref = read(a / "dev/025.json.gz")
    actor = a / "actor-extend"
    names = ["unknown"] + load(Path("names.json"))
    out = a / "finish-trial"
    manifest(
        out,
        dict(
            schedule=digest(a / "dev/settings.json"),
            case=digest(src),
        source=digest(Path(__file__)),
            policy=digest(Path(__file__).with_name("jepa_finish.py")),
            actor=digest(actor),
            original=digest(Path("actor")),
            experiment="Post hoc diagnostic of a known development example. One plan starting at the chosen prompt and one starting at the opening.",
        ),
    )
    records = {}
    for start in (case["action"]["index"], 0):
        f = out / f"{start:03}.json.gz"
        if not f.exists():
            h = Host(g["file"], g["pair"], "115", MODE, actor=actor)
            try:
                game = duel(Watch(h, segments=True), ref, seat, start, names)
            finally:
                h.close()
            save(f, game)
        d = read(f)
        print(
            "start",
            start,
            "probes",
            [p["index"] for p in d["probes"]],
            "moves",
            [(m["index"], m["teacher"], m["alternative"]) for m in d["changes"]],
            "end",
            d["end"],
            flush=True,
        )
        replay = partial(g, d, len(d["changes"]))
        check(
            all(replay.get(k) == d["end"].get(k) for k in ("turn", "life", "winner")),
            "bad replay",
        )
        records[start] = dict(
            file=f.name,
            sha=digest(f),
            changes=d["changes"],
            end=d["end"],
            replay=replay,
        )
        print("verified", start, flush=True)
    (out / "result.json").write_text(
        json.dumps(dict(plan=digest(out / "settings.json"), games=records), indent=2)
        + "\n"
    )


if __name__ == "__main__":
    run(Path(sys.argv[1]))
