"""Prospective matched comparison of 5.26M card models on new training matchups."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch

from jepa_bulk import verified
from jepa_card_player import CardPlayer, model_path
from jepa_card_train import files, inputs, load
from jepa_deltas import jobs
from jepa_features import digest
from jepa_worlds import manifest

RUNS = {"jepa": "cards-medium-38x25-w1", "control": "cards-medium-38x25-w0"}
FIRST, STOP, BULK = 38, 49, 25
MARGIN = 0.032


def held_jobs(plan, bulk):
    if len(plan) < 8 * STOP or len(bulk) < 8 * BULK:
        raise ValueError("not enough matchups")
    train = plan[: FIRST * 8] + bulk[: BULK * 8]
    held = plan[FIRST * 8 : STOP * 8]
    key = lambda job: tuple(sorted(job["pair"]))
    train_pairs = {key(j) for j in train}
    held_pairs = {key(j) for j in held}
    train_ids = [s for j in train for s in j["seeds"]]
    test_ids = [s for j in held for s in j["seeds"]]
    if (
        not train_pairs.isdisjoint(held_pairs)
        or len(held_pairs) != len(held)
        or len(set(train_ids + test_ids)) != len(train_ids) + len(test_ids)
    ):
        raise ValueError("held-out matchup or seed reused")
    return held


def plan(root, out):
    held = held_jobs(jobs(0), jobs(1))
    training = files(root, 1, FIRST) + verified(root, 1, BULK)
    cfg = json.loads((root / RUNS["jepa"] / "settings.json").read_text())
    if (
        not cfg["full"]
        or cfg["smoke"]
        or cfg["steps"]
        or cfg["epochs"] != 1
        or cfg["size"] != "medium"
        or cfg["weight"] != 1
        or cfg["limit"] != FIRST
        or cfg["bulk"] != 1
        or cfg["bulk_limit"] != BULK
        or cfg["shards"] != [sha for _, sha in training]
    ):
        raise ValueError("unexpected training schedule")
    spec = dict(
        models={"jepa": cfg, "control": dict(cfg, weight=0.0)},
        names=RUNS,
        jobs=held,
        first=FIRST,
        stop=STOP,
        margin=MARGIN,
        primary="paired action MSE difference, JEPA minus control",
        cluster="unordered matchup",
        bootstrap=10000,
        seed=59921,
        source={
            n: digest(Path(__file__).with_name(n))
            for n in (
                "jepa_scale.py",
                "jepa_card_player.py",
                "jepa_card_train.py",
                "jepa_bulk.py",
                "jepa_deltas.py",
                "jepa_features.py",
                "jepa_transformer.py",
            )
        },
    )
    manifest(out, spec)
    return spec


def check_models(root, spec):
    models = {}
    checksums = {}
    for arm, label in RUNS.items():
        path = model_path(root, label)
        state = torch.load(path, map_location="cpu", weights_only=True)
        config = spec["models"][arm]
        result = json.loads((path.parent / "result.json").read_text())
        if (
            state["config"] != config
            or json.loads((path.parent / "settings.json").read_text()) != config
            or digest(path) != result["sha256"]
            or result["history"] != state["history"]
            or len(state["history"]) != 1
        ):
            raise ValueError("wrong matched model")
        visits = tuple(state["history"][0][k] for k in ("step", "seen"))
        if models and visits != first:
            raise ValueError("unmatched training volumes")
        first = visits
        del state
        models[arm] = CardPlayer(None, path).net
        checksums[arm] = result["sha256"]
    return models, checksums


@torch.inference_mode()
def estimates(net, shard, data):
    obs = inputs(shard, data["state"], data["seat"])
    tokens, z = net.encoder(obs)
    slots = torch.from_numpy(
        np.column_stack([data["action"], data["base"]]).astype(np.int64)
    )
    action = net.select(tokens, slots)
    preds = {}
    q = []
    for h in (0, 1):
        _, estimate = net.forecast(
            z[:, None, :].expand_as(action), action, torch.full((len(data), 1), h)
        )
        q.append(estimate.sigmoid())
        a, b = data["future"][:, h], data["reference"][:, h]
        take = (a >= 0) & (b >= 0)
        if not take.any():
            continue
        pair = [
            net.encoder(inputs(shard, i[take], data["seat"][take]))[1] for i in (a, b)
        ]
        preds[f"leaf_{1+2*h}"] = (
            take,
            (net.value(pair[0]).sigmoid() - net.value(pair[1]).sigmoid())
            .flatten()
            .numpy(),
        )
    scores = torch.stack(q).mean(0)
    preds["action"] = (np.ones(len(data), bool), (scores[:, 0] - scores[:, 1]).numpy())
    return preds


def report(rows, nboot=10000, seed=59921):
    group, deal, truth, jepa, control = np.asarray(rows, dtype=np.float64).T
    if not np.isfinite(rows).all() or not np.isin(truth, [-1, -0.5, 0, 0.5, 1]).all():
        raise ValueError("invalid comparison")
    if np.any(np.abs([jepa, control]) > 1):
        raise ValueError("gain out of range")
    idx = np.unique(group, return_inverse=True)[1].reshape(-1)
    counts = np.bincount(idx)
    keys = np.random.default_rng(seed).integers(len(counts), size=(nboot, len(counts)))

    def compare(d):
        per_group = np.bincount(idx, weights=d)
        boot = per_group[keys].sum(1) / counts[keys].sum(1)
        return dict(
            difference=float(d.mean()),
            interval95=np.quantile(boot, [0.025, 0.975]).tolist(),
        )

    def describe(p):
        selected = p >= MARGIN
        return dict(
            mse=float(np.mean((p - truth) ** 2)),
            rescued_ranked=int(((p > 0) & (truth > 0)).sum()),
            harms_ranked=int(((p < 0) & (truth < 0)).sum()),
            selected=int(selected.sum()),
            rescues=int((selected & (truth > 0)).sum()),
            harms=int((selected & (truth < 0)).sum()),
            net=float(truth[selected].sum()),
            distinct_rescue_deals=int(len(set(deal[selected & (truth > 0)]))),
        )

    return dict(
        rows=len(rows),
        matchups=len(counts),
        deals=len(set(deal)),
        rescues=int((truth > 0).sum()),
        harms=int((truth < 0).sum()),
        jepa=describe(jepa),
        control=describe(control),
        mse=compare((jepa - truth) ** 2 - (control - truth) ** 2),
        net_per_pair=compare(
            truth * ((jepa >= MARGIN).astype(float) - (control >= MARGIN).astype(float))
        ),
    )


def run(root, out, register):
    torch.set_num_threads(1)
    spec = plan(root, out)
    print(
        len(spec["jobs"]),
        "reserved matchups",
        digest(out / "settings.json"),
        flush=True,
    )
    if register:
        return
    models, check = check_models(root, spec)
    paths = files(root, 1, STOP)[FIRST:]
    if set(sha for _, sha in paths).intersection(spec["models"]["jepa"]["shards"]):
        raise ValueError("training shard reused")
    samples = {k: [] for k in ("action", "leaf_1", "leaf_3")}
    for j, (p, sha) in enumerate(paths):
        allowed = {
            s: i
            for i, job in enumerate(spec["jobs"])
            if i // 8 == j
            for s in job["seeds"]
        }
        shard = load(p)
        x = shard["examples"]
        if not set(x["deal"]).issubset(allowed):
            raise ValueError("unexpected held-out deal")
        pairs = x[x["base"] != x["action"]]
        for start in range(0, len(pairs), 64):
            d = pairs[start : start + 64]
            a, b = [estimates(models[k], shard, d) for k in ("jepa", "control")]
            if a.keys() != b.keys():
                raise ValueError("mismatched evaluation rows")
            for k in a:
                take, scores = a[k]
                if not np.array_equal(take, b[k][0]):
                    raise ValueError("different masks")
                for r, u, v in zip(d[take], scores, b[k][1], strict=True):
                    samples[k].append(
                        (
                            allowed[r["deal"]],
                            r["deal"],
                            r["winner"] - r["teacher"],
                            u,
                            v,
                        )
                    )
        print(j + FIRST, len(pairs), flush=True)
    np.savez(out / "predictions.npz", **{k: np.asarray(v) for k, v in samples.items()})
    results = dict(
        schedule=digest(out / "settings.json"),
        models=check,
        shards=[sha for _, sha in paths],
        predictions=digest(out / "predictions.npz"),
        columns=["matchup", "deal", "outcome", "jepa", "control"],
        results={
            k: report(v, spec["bootstrap"], spec["seed"]) for k, v in samples.items()
        },
    )
    (out / "result.json").write_text(json.dumps(results, indent=2) + "\n")
    print(results["results"]["action"])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--register", action="store_true")
    run(**vars(p.parse_args()))
