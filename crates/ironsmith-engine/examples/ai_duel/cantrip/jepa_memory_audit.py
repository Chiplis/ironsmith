"""Verify the two-way classifier and reproduce decisions from real teacher prefixes."""

import json, sys, time
from pathlib import Path
from collections import Counter
import numpy as np
import torch
from jepa_memory import (
    ARMS,
    FIRST,
    SPLIT,
    LIMIT,
    MODELS,
    visible_row,
    target_status,
    CAST,
    sha,
    CardPlayer,
    unpack,
)
from jepa_memory_live import Adviser, export
from jepa_frontier import digest, load, check
from jepa_worlds import manifest
from jepa_swing_study import data
from jepa_memory_kernel import RULES

HERE = Path(__file__).resolve().parent


def setup(a):
    out = a / "memory-audit"
    enc = Path("upstream/crates/cantrip-obs/src/encode.rs")
    check(
        '("game", ["active", "priority", "asked", "source"])' in enc.read_text(),
        "bad source layout",
    )
    manifest(
        out,
        dict(
            code={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
            study=digest(a / "memory-study/settings.json"),
            layout=digest(enc),
            dev=digest(a / "dev/settings.json"),
            selection="For each training check shard take the first decision with a remembered priority action, the first without it, and the first target with an absent source following a cast when available. Skip duplicates. The development count uses all 48 deals for prompt coverage only.",
            checks="Recompute direction gradients in dense parameter space, reproduce predictions from ordinary gameplay calls, and verify the previous action on every selected prefix. No change to the training or check sets.",
        ),
    )
    return out


def coverage(a):
    files = {}
    tot = Counter()
    games = load(a / "dev/settings.json")
    check(games["split"] == "development" and len(games["games"]) == 48, "wrong split")
    for i, g in enumerate(games["games"]):
        p = a / f"dev/{i:03}.json.gz"
        files[p.name] = digest(p)
        game = load(p)
        check(
            game["game"] == g and g["file"] == "train.json",
            "wrong development trajectory",
        )
        for j, row in enumerate(game["rows"]):
            if row["ask"] != "ChooseTarget":
                continue
            tot["targets"] += 1
            if target_status(row) != 1:
                continue
            tot["missing"] += 1
            prev = game["rows"][j - 1] if j else None
            if (
                not prev
                or prev["actor"] != row["actor"]
                or prev["turn"] != row["turn"]
                or prev["ask"] != "Priority"
            ):
                continue
            raw = bytes.fromhex(prev["x"])
            x = unpack([raw])
            pos = raw[3] + prev["base"]
            if x["cats"][0, pos, 8] == CAST:
                tot["immediately_after_cast"] += 1
                obj = x["ptrs"][0, pos, 0]
                tot["named"] += int(obj != 255 and x["card"][0, obj] > 0)
    return dict(files=files, counts=dict(tot))


def normalized(a):
    x = a.astype(np.float64)
    length = np.sqrt((x * x).sum(axis=2, keepdims=True))
    return (x / np.maximum(length, 1e-6)).reshape(len(x), -1) * (0.5**0.5)


def rederive(d, a, files, arm, rule):
    futures = d[arm + "_delta"][:, 1:]
    x = normalized(futures)
    with_prior = []
    kinds = []
    for j in files:
        with np.load(a / f"memory/{j:03}.npz", allow_pickle=False) as z:
            with_prior.append(z[arm])
            kinds.append(z["meta"][:, 2])
    if rule == "memory":
        h = normalized(np.concatenate(with_prior))
    elif rule == "kind":
        h = (np.concatenate(kinds)[:, None] == np.array([1, 2, 3])).astype(float)
    else:
        h = np.empty((len(x), 0))
    return x, np.column_stack([np.ones(len(x)), h])


def audit_heads(a, out):
    src = a / "memory-study"
    report = load(src / "result.json")
    path = src / "predictions.npz"
    check(
        digest(path) == report["predictions"]
        and digest(src / "heads/settings.json") == report["heads"],
        "bad study",
    )
    h = load(src / "heads/settings.json")["models"]
    raw = load(a / "swing-vectors/result.json")
    d1 = data(a, raw, FIRST, SPLIT)
    d2 = data(a, raw, SPLIT, LIMIT)
    mask = d1["y"] != 0
    y = (d1["y"][mask] > 0).astype(float)
    checks = {}
    with np.load(path, allow_pickle=False) as pred, np.load(
        out / "player.npz", allow_pickle=False
    ) as z:
        for arm in ARMS:
            for rule in RULES:
                key = arm + "_" + rule
                w, b = z[key], float(z[key + "_bias"])
                x, c = rederive(d1, a, range(FIRST, SPLIT), arm, rule)
                x, c = x[mask], c[mask]
                prob = 1 / (1 + np.exp(-(b + np.sum((x @ w) * c, axis=1))))
                grad = x.T @ ((prob - y)[:, None] * c) + h[key]["penalty"] * w
                mag = float(max(abs((prob - y).sum()), np.max(abs(grad))))
                xt, ct = rederive(d2, a, range(SPLIT, LIMIT), arm, rule)
                expected = b + np.sum((ct @ w.T) * xt, axis=1)
                error = float(np.max(abs(pred[key] - expected)))
                check(error < 1e-7 and mag < 2e-5, "fit did not reproduce " + key)
                checks[key] = dict(gradient=mag, error=error)
    return checks


def sample(a, out):
    study = a / "memory-study"
    roots = load(a / "recurrence/result.json")["files"]
    models = {k: CardPlayer(None, a / MODELS[k] / "model.pt").net for k in ARMS}
    results = []
    with np.load(study / "predictions.npz", allow_pickle=False) as p:
        offset = 0
        for j in range(SPLIT, LIMIT):
            with np.load(a / f"memory/{j:03}.npz", allow_pickle=False) as m:
                meta = m["meta"]
                prior_ids = m["prior_ids"]
                slots = m["prior_slots"]
            dest = a / f"recurrence/{j:03}.json.gz"
            check(digest(dest) == roots[dest.name], "bad roots")
            rows = load(dest)["rows"]
            picks = []
            for subset in [
                meta[:, 2] != 0,
                meta[:, 2] == 0,
                (meta[:, 2] == 2) & (meta[:, 3] == 1),
            ]:
                if subset.any():
                    picks.append(int(np.flatnonzero(subset)[0]))
            for k in sorted(set(picks)):
                idx = k + offset
                entry = rows[k]
                seat = entry["seat"]
                job = entry["job"]
                check(8 * j <= job < 8 * (j + 1), "wrong job")
                traces = load(a / f"card-games-0/{job:04}.json.gz")
                (game,) = [g for g in traces if g["seed"] == entry["seed"]]
                r = visible_row(game["rows"][entry["index"]])
                agent = Adviser(seat, models, out / "player.npz")
                for old in game["rows"][: entry["index"]]:
                    if old["actor"] == seat:
                        agent.remember(visible_row(old), old["base"])
                prev = agent.past.before(r)
                check(
                    sha(bytes.fromhex(r["x"])) == p["ids"][idx] == entry["observation"],
                    "wrong observation",
                )
                if prev:
                    check(
                        sha(prev[0]) == prior_ids[k]
                        and tuple(slots[k]) == prev[2:4]
                        and prev[4] == meta[k, 2],
                        "misaligned memory",
                    )
                else:
                    check(meta[k, 2] == 0 and prior_ids[k] == "", "missing memory")
                pred = agent.logits(r, [entry["other"]])
                err = float(
                    max(abs(float(v[0]) - p[key][idx]) for key, v in pred.items())
                )
                check(err < 0.0001, "live mismatch " + str((j, k, err)))
                for agree in (True, False):
                    check(
                        agent.resolve(r, entry["other"], agree, agree)
                        == (entry["other"] if agree else r["base"]),
                        "changed consensus",
                    )
                results.append(
                    dict(
                        shard=j,
                        offset=k,
                        history=bool(prev),
                        target=r["ask"] == "ChooseTarget",
                        error=err,
                    )
                )
            offset += len(rows)
        check(
            offset == len(p["ids"]) == 2388 and len(results) >= 28, "incomplete sample"
        )
    return results


def run(a):
    torch.set_num_threads(1)
    out = setup(a)
    path = out / "coverage.json"
    if not path.exists():
        info = coverage(a)
        path.write_text(json.dumps(info, indent=2))
    print("development coverage", load(path)["counts"], flush=True)
    if "--follow" in sys.argv:
        while not (a / "memory-study/result.json").exists():
            time.sleep(10)
    export(a, out / "player.npz")
    heads = audit_heads(a, out)
    print("max gradient", max(v["gradient"] for v in heads.values()), flush=True)
    rows = sample(a, out)
    result = dict(
        plan=digest(out / "settings.json"),
        coverage=digest(path),
        study=digest(a / "memory-study/result.json"),
        player=digest(out / "player.npz"),
        heads=heads,
        examples=rows,
    )
    dest = out / "result.json"
    if dest.exists():
        check(load(dest) == result, "changed audit")
    else:
        dest.write_text(json.dumps(result, indent=2))
    print("live", len(rows), max(r["error"] for r in rows), flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
