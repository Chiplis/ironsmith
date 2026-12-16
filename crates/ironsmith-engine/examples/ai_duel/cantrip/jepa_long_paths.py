"""Extend the 38-shard development corpus from five to nine future boundaries."""

from pathlib import Path
import json, sys
import numpy as np
import torch

from jepa_advantage import points
from jepa_contrast import groups
from jepa_deltas import check_game, jobs
from jepa_dual import DualRater
from jepa_features import digest
from jepa_joint_outcomes import Guide
from jepa_paths import LIMIT, SPLIT, STEPS, boundary_index, encode, spec, timeline
from jepa_path_value import inputs
from jepa_frontier import check, load
from jepa_worlds import manifest, read

DEPTH = 9


def prompts(line, start, offset, depth=DEPTH):
    """Visible decisions that the actor encoded, excluding moves before the fork."""
    counts = np.zeros(depth, dtype=int)
    for r in line["rows"]:
        t = r["turn"] - start
        if 0 <= t < depth:
            counts[t] += 1
    check(0 <= offset < counts[0], "missing first prompt")
    counts[0] -= offset
    return counts


def cases(game, lookup):
    if "winner" not in game["end"]:
        return
    for b in game["branches"]:
        if "winner" not in b["end"]:
            continue
        seat, t = b["seat"], b["turn"]
        lines = (game, b)
        y = [points(line["end"]["winner"], seat) for line in lines]
        steps = [timeline(line, t, seat, lookup, DEPTH) for line in lines]
        cost = [prompts(game, t, b["index"]), prompts(b, t, 0)]
        yield game["seed"], t, seat, y, steps, cost


def setup(a, out):
    short = a / "paths-38"
    base = spec(a)
    report = load(short / "result.json")
    check(
        base == load(short / "settings.json")
        and digest(short / "settings.json") == report["settings"]
        and len(report["parts"]) == LIMIT == 38
        and SPLIT == 24,
        "wrong base",
    )
    plan = dict(
        program=digest(__file__),
        paths=digest(short / "result.json"),
        split=SPLIT,
        limit=LIMIT,
        depth=DEPTH,
        old=STEPS,
        measures="Simulated turn advances count through the ending turn. Encoded prompt counts start at the fork. Neither is elapsed time or a measurement of all native callbacks.",
    )
    manifest(out, plan)
    return base, report


def validate(d, short):
    n = len(d["x"])
    x, t = inputs(d["x"], d["end"], DEPTH)
    check(
        d["cost"].shape == (n, 2, DEPTH)
        and np.all(d["cost"] >= 0)
        and np.all(d["cost"][:, :, 0] > 0)
        and not np.any(d["cost"][:, :, 1:][t[:, :, :-1]]),
        "invalid decision counts",
    )
    check(
        all(
            np.array_equal(d[k], short[k])
            for k in ("deal", "group", "turn", "seat", "y")
        )
        and np.array_equal(t[:, :, :STEPS], short["end"])
        and np.allclose(x[:, :, :STEPS], short["x"], rtol=0, atol=1e-6),
        "changed prefix",
    )
    check(not np.any(t & (x[:, :, :, 0] != d["y"][:, :, None])), "wrong result")
    return float(np.max(np.abs(x[:, :, :STEPS] - short["x"])))


def build(a):
    torch.set_num_threads(1)
    out = a / "long-paths"
    base, report = setup(a, out)
    guide, joint = Guide(a), DualRater(a / "dual.pt")
    schedule = jobs(0)
    mapping = groups(base["shards"], SPLIT)
    parts = []
    for j, sha in enumerate(base["shards"]):
        dest = out / f"{j:03}.npz"
        source = a / "paths-38" / dest.name
        check(digest(source) == report["parts"][j]["sha"], "changed paths")
        if not dest.exists():
            path = a / "card-data-0" / dest.name
            features = a / "siblings-38" / dest.name
            check(
                digest(path) == sha and digest(features) == base["features"][j],
                "altered shard",
            )
            with np.load(path, allow_pickle=False) as packed, np.load(
                features, allow_pickle=False
            ) as f:
                hashes = json.loads(str(packed["meta"]))["hashes"]
                lookup = boundary_index(packed, f)
                rows = []
                for k, h in zip(range(8 * j, 8 * j + 8), hashes, strict=True):
                    p = a / "card-games-0" / f"{k:04}.json.gz"
                    check(digest(p) == h, "changed game")
                    job = schedule[k]
                    for g, seed in zip(read(p), job["seeds"], strict=True):
                        check_game(g, job, seed)
                        rows.extend(cases(g, lookup))
                d = {
                    k: np.asarray(c)
                    for k, c in zip(
                        ("deal", "turn", "seat", "y", "idx", "cost"),
                        zip(*rows),
                        strict=True,
                    )
                }
                d["x"], d["end"] = encode(f["x"], d.pop("idx"), d["y"], guide, joint)
                d["group"] = np.asarray([mapping[seed][1] for seed in d["deal"]])
                with np.load(source, allow_pickle=False) as old:
                    validate(d, old)
                tmp = dest.with_suffix(".tmp.npz")
                np.savez(tmp, **d)
                tmp.replace(dest)
        with np.load(dest, allow_pickle=False) as d, np.load(
            source, allow_pickle=False
        ) as old:
            delta = validate(d, old)
            parts.append(
                dict(sha=digest(dest), count=len(d["x"]), prefix_difference=delta)
            )
            print(j, parts[-1]["count"], delta, flush=True)
    result = dict(
        settings=digest(out / "settings.json"),
        parts=parts,
        decisions=sum(r["count"] for r in parts),
    )
    check(result["decisions"] == report["decisions"], "lost examples")
    (out / "result.tmp").write_text(json.dumps(result, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")


if __name__ == "__main__":
    build(Path(sys.argv[1]))
