"""Verify the paired league, terminal puzzles and held-out forecast scores."""

import csv
import json
from pathlib import Path
import torch
import academy_bench as league
from train_unified import Evaluator, read, assess

RIVALS = ("115", "120", "121b")


def lines(path):
    return list(map(json.loads, path.read_text().splitlines()))


def opportunities(data):
    result = []
    for k in range(3):
        windows = [r for r in data if r[1] == k]
        result.append(
            dict(
                menus=len(windows),
                better=sum(
                    max(a[0] for a in y) > y[base][0] for _, _, base, _, y in windows
                ),
                worse=sum(
                    min(a[0] for a in y) < y[base][0] for _, _, base, _, y in windows
                ),
            )
        )
    return result


@torch.no_grad()
def puzzles(root):
    torch.set_num_threads(1)
    model = league.read(root / "v122.json")["unified"]
    net = Evaluator()
    for key in ("first", "second", "output"):
        layer = getattr(net, key)
        layer.weight.copy_(torch.tensor(model[key]["w"]))
        layer.bias.copy_(torch.tensor(model[key]["b"]))
    forecast = root / "forecasts.jsonl"
    rows, counts = read([forecast])
    fit = league.read(root / "fit.json")
    report = assess(net, rows, model["margins"], fit["prior"])
    report["counts"] = counts
    teach, _ = read(sorted(root.glob("teach?.jsonl")))
    if set(r[0] for r in teach) & set(r[0] for r in rows):
        raise ValueError("training and test seeds overlap")
    report["test_opportunities"] = opportunities(rows)
    report["fitting_opportunities"] = opportunities(
        [r for r in teach if (r[0] // 3) % 7]
    )
    decisions = [
        d
        for f in (root / "real").glob("*.jsonl")
        for g in lines(f)
        for d in g["decisions"]
    ]
    report["constructed_by_task"] = [
        sum(d["kind"] == k for d in decisions) for k in range(3)
    ]
    games = {v: lines(root / f"test{v}.jsonl") for v in (*RIVALS, "122")}
    probe = lines(forecast)
    if any(
        [g["seed"] for g in stream] != list(range(122600000, 122601200))
        for stream in [probe, *games.values()]
    ):
        raise ValueError("unaligned seeds")
    if any(
        any(p["base"][k] != t["base"][k] for k in ("turns", "win"))
        for p, t in zip(probe, games["115"])
    ):
        raise ValueError("forecast probe changed self-play")
    results = {}
    for v, stream in games.items():
        outcomes = [s["base"]["win"] for s in stream]
        if any(a not in (0, 0.5, 1) for a in outcomes):
            raise ValueError("missing terminal result")
        diff = [a["base"]["win"] - b for a, b in zip(games["122"], outcomes)]
        results[v] = dict(
            wins=outcomes.count(1),
            draws=outcomes.count(0.5),
            games=len(stream),
            by_task=[
                sum(g["base"]["win"] for g in stream if g["kind"] == k)
                for k in range(3)
            ],
            gains_122=sum(t > 0 for t in diff),
            losses_122=sum(t < 0 for t in diff),
        )
    return dict(puzzles=results, forecast=report)


def head_to_head(root):
    data = []
    result = {}
    schedule = league.read(root / "schedule.json")
    for v in RIVALS:
        sets = {}
        for key, jobs in schedule.items():
            folder = key + v
            manifest = league.read(root / folder / "manifest.json")
            if (
                manifest["jobs"] != jobs
                or manifest["model"] != "v122.json"
                or manifest["rival"] != f"v{v}.json"
            ):
                raise ValueError("wrong opponent or panel")
            events = {
                (s, g["seat"]): g["events"][g["seat"]]
                for _, _, s in jobs
                for g in lines(root / folder / f"{s}.jsonl")
            }
            rows = list(league.collect(root, [folder]))
            for row in rows:
                e = events[row["seed"], row["seat"]]
                changes = {
                    k: e.get("unified_" + k, 0)
                    for k in ("resource", "defense", "target")
                }
                row.pop("waited")
                row.update(
                    rival="v" + v,
                    changed=sum(changes.values()),
                    retained=e.get("unified_keep", 0),
                    **changes,
                )
            sets[key] = rows
        sets["total"] = [r for group in sets.values() for r in group]
        data.extend(sets["total"])
        result[v] = {}
        for key, rows in sets.items():
            # Supply the legacy wait counter only for the shared bootstrap routine.
            stats = league.paired([dict(r, waited=0) for r in rows])
            stats.update(
                {
                    k: sum(r[k] for r in rows)
                    for k in ("resource", "defense", "target", "retained")
                }
            )
            result[v][key] = stats
    with (root / "games.csv").open("w", newline="") as out:
        w = csv.DictWriter(out, fieldnames=data[0])
        w.writeheader()
        w.writerows(data)
    return result


if __name__ == "__main__":
    root = Path.cwd()
    result = puzzles(root)
    result["league"] = head_to_head(root)
    (root / "results.json").write_text(json.dumps(result, indent=2) + "\n")
