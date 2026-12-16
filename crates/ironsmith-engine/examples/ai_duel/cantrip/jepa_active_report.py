"""Measure paired active versus uniform discovery yield and CPU cost."""

import argparse
from collections import Counter
import json
from pathlib import Path

import numpy as np
from jepa_active import read, validate, schedule
from jepa_features import digest


def count(g):
    validate(g)
    stats = Counter(
        games=1,
        cpu=g["cpu"],
        seconds=g["seconds"],
        teacher_errors=int("error" in g["end"]),
    )
    if stats["teacher_errors"]:
        return stats
    stats["candidates"] = g["candidates"]
    for stage in g["stages"]:
        stats["at_" + str(stage["depth"])] += len(stage["picked"])
    for trial in g["trials"]:
        stats["started"] += 1
        same = any(v["depth"] == 1 and v["same"] for v in trial.get("views", []))
        stats["identical"] += int(same)
        if "end" not in trial:
            stats["screened"] += 1
            continue
        if "error" in trial["end"]:
            stats["failed"] += 1
            continue
        seat = trial["row"]["actor"]
        before = g["end"]["winner"] == seat
        after = trial["end"]["winner"] == seat
        stats["complete"] += 1
        stats["losing_seat"] += int(not before)
        stats["rescues"] += int(after and not before)
        stats["harms"] += int(before and not after)
        if same:
            stats["same_finished"] += 1
            stats["same_changed"] += int(after != before)
        w = 1.0 / trial["prob"]
        stats["ipw"] += w
        stats["ipw2"] += w * w
        stats["weighted_rescues"] += w * int(after and not before)
        stats["weighted_changes"] += w * int(after != before)
    return stats


def metrics(rows):
    c = Counter()
    for row in rows:
        c.update(row)
    total = c["complete"]
    changes = c["rescues"] + c["harms"]
    return dict(
        counts=c,
        change_rate=changes / total if total else None,
        rescue_rate=c["rescues"] / total if total else None,
        simulations_per_rescue=c["started"] / c["rescues"] if c["rescues"] else None,
        completions_per_rescue=total / c["rescues"] if c["rescues"] else None,
        changes_per_cpu_hour=3600 * changes / c["cpu"],
        rescues_per_cpu_hour=3600 * c["rescues"] / c["cpu"],
        effective_pairs=c["ipw"] ** 2 / c["ipw2"] if c["ipw2"] else None,
        weighted_rescue_rate=c["weighted_rescues"] / c["ipw"] if c["ipw"] else None,
        weighted_change_rate=c["weighted_changes"] / c["ipw"] if c["ipw"] else None,
    )


def summarize(root, out):
    cfg = json.loads((out / "settings.json").read_text())
    plan = cfg["plan"]
    if (
        cfg["actor"] != digest(root / cfg.get("actor_name", "actor-stages"))
        or cfg["impact"] != digest(root / cfg["selector"] / "impact.pt")
        or plan != schedule((plan[0]["seed"] - 240000000) // 101, len(plan))
        or any(digest(p) != d for p, d in cfg["files"].items())
    ):
        raise ValueError("changed experiment")
    files = {}
    arms = [[], []]
    for i, job in enumerate(plan):
        pair = []
        for arm in (0, 1):
            path = out / f"{i:05}-{arm}.npz"
            files[path.name] = digest(path)
            g, raw = read(path)
            if (
                g["seed"] != job["seed"]
                or g["pair"] != job["pair"]
                or g["uniform"] != bool(arm)
                or (g.get("generation", 1) == 2)
                != ("winner" in g["end"] and cfg.get("actor_name") == "actor-bulk")
            ):
                raise ValueError("wrong sample")
            for r in g.get("trials", []):
                for view in r.get("views", []):
                    ref = view["reference"]
                    if view["same"] != (ref is not None and raw[ref] == raw[view["x"]]):
                        raise ValueError("bad boundary comparison")
            pair.append((g["end"], g.get("teacher"), g.get("candidates")))
            arms[arm].append(count(g))
        if pair[0] != pair[1]:
            raise ValueError("different teacher replay")
    active, uniform = map(metrics, arms)
    # Whole-deal resampling preserves both strategies and all forks.
    rng = np.random.default_rng(4231)
    idx = rng.integers(0, len(plan), (4096, len(plan)))

    def rate(records):
        rescues = np.array([c["rescues"] for c in records])
        cpu = np.array([c["cpu"] for c in records])
        return 3600 * rescues[idx].sum(1) / cpu[idx].sum(1)

    diff = rate(arms[0]) - rate(arms[1])
    result = dict(
        settings=digest(out / "settings.json"),
        files=files,
        active=active,
        uniform=uniform,
        gain_per_cpu_hour=active["rescues_per_cpu_hour"]
        - uniform["rescues_per_cpu_hour"],
        interval95=np.quantile(diff, [0.025, 0.975]).tolist(),
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print("active", active, flush=True)
    print("uniform", uniform, flush=True)
    print("difference", result["gain_per_cpu_hour"], result["interval95"], flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    summarize(**vars(p.parse_args()))
