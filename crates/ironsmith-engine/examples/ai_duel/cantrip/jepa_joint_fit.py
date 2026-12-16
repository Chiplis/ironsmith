"""Train the paired outcome estimator on all same-turn sibling continuations."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch
from torch.nn.utils import clip_grad_norm_

from jepa_contrast import groups
from jepa_features import digest
from jepa_joint_outcomes import Guide, Joint, advantage, objective, prediction_loss
from jepa_race import assets
from jepa_reversal import evaluate
from jepa_siblings import SPLIT, LIMIT
from jepa_transformer import ema
from jepa_worlds import manifest

ARMS = {"supervised": 0.0, "jepa": 0.25}
SEEDS = (1231, 7057)
EPOCHS = 10
CAP = 160
BATCH = 768


def register(root, folder, out):
    settings = json.loads((folder / "settings.json").read_text())
    source = json.loads((root / "scale-38x25/settings.json").read_text())
    if (
        settings["schema"] != 1
        or settings["split"] != SPLIT
        or settings["assets"] != assets()
        or settings["shards"] != source["models"]["jepa"]["shards"][:LIMIT]
        or any(
            digest(Path(__file__).with_name(f)) != v
            for f, v in settings["code"].items()
        )
    ):
        raise ValueError("unexpected data, extractor or split")
    groups(settings["shards"], SPLIT)
    spec = dict(
        schema=1,
        features=digest(folder / "settings.json"),
        split=SPLIT,
        limit=LIMIT,
        arms=ARMS,
        seeds=list(SEEDS),
        epochs=EPOCHS,
        batch=BATCH,
        cap=CAP,
        margin=0.032,
        primary="mean squared outcome change error for decisions with both horizons, JEPA minus supervised",
        baseline="Guide Long on the same paired positions",
        bootstrap="5000 unordered matchup draws",
        source={
            f: digest(Path(__file__).with_name(f))
            for f in (
                "jepa_joint_fit.py",
                "jepa_joint_outcomes.py",
                "jepa_contrast.py",
                "jepa_reversal.py",
                "jepa_transformer.py",
            )
        },
        models={f: digest(root / f) for f in ("position.pt", "race.pt")},
    )
    manifest(out, spec)
    return spec


def merge(parts):
    """Rebase only indices. Keep negative sentinels for unavailable forecasts."""
    shift, offset = 0, 0
    groups = []
    for part in parts:
        d = part.copy()
        for k in ("state", "future", "queries"):
            d[k] = np.where(d[k] >= 0, d[k] + shift, -1)
        d["pairs"] = d["pairs"] + offset
        groups.append(d)
        shift += len(d["x"])
        offset += len(d["state"])
    return {k: np.concatenate([d[k] for d in groups]) for k in groups[0]}


def read(folder, lo, hi, guide):
    if not 0 <= lo < hi <= LIMIT or lo < SPLIT < hi:
        raise ValueError("cannot pool training and check data")
    meta = json.loads((folder / "result.json").read_text())
    if len(meta["parts"]) != LIMIT or meta["settings"] != digest(
        folder / "settings.json"
    ):
        raise ValueError("unexpected boundary dataset")
    schedule = groups(meta["parts"], SPLIT)
    data = []
    for j in range(lo, hi):
        path = folder / f"{j:03}.npz"
        if digest(path) != meta["parts"][j]["sha"]:
            raise ValueError("changed shard")
        with np.load(path, allow_pickle=False) as f:
            d = {k: f[k] for k in f.files}
        if any(
            schedule[x][0] != j
            for key in ("deal", "root_deal")
            for x in np.unique(d[key])
        ):
            raise ValueError("unexpected deal")
        d["group"] = np.array([schedule[s][1] for s in d["root_deal"]])
        data.append(d)
    d = merge(data)
    d["x"] = torch.from_numpy(d["x"])
    d["guide"] = torch.cat([guide(b) for b in d["x"].split(2048)])
    if not d["guide"].isfinite().all():
        raise ValueError("nonfinite guide")
    return d


def buckets(d):
    i, j = d["pairs"].T
    for name in ("deal", "turn", "seat"):
        if not np.array_equal(d[name][i], d[name][j]):
            raise ValueError("unpaired boundary")
    deals = d["deal"][i]
    order = np.argsort(deals, kind="stable")
    return np.split(order, np.flatnonzero(np.diff(deals[order])) + 1)


def fit(d, weight, seed, epochs=EPOCHS):
    torch.manual_seed(seed)
    rng = np.random.default_rng(seed)
    x = d["x"]
    model = Joint(x.shape[1])
    target = model.target() if weight else None
    opt = torch.optim.AdamW(model.parameters(), lr=0.0018, weight_decay=0.04)
    sets = buckets(d)
    state = torch.from_numpy(d["state"]).long()
    future = torch.from_numpy(d["future"]).long()
    y = torch.from_numpy(d["y"])
    pairs = torch.from_numpy(d["pairs"]).long()
    log = []
    for e in range(epochs):
        selected = np.concatenate(
            [b if len(b) <= CAP else rng.choice(b, CAP, replace=False) for b in sets]
        )
        rng.shuffle(selected)
        total = 0
        count = 0
        for start in range(0, len(selected), BATCH):
            batch = pairs[selected[start : start + BATCH]]
            h = torch.from_numpy(rng.integers(2, size=len(batch)))
            selected_states = state[batch]
            z = model.body(x[selected_states])
            logits, v = model.joint(z, d["guide"][selected_states])
            loss = objective(logits, v, y[batch])
            if weight:
                dest = future[batch, h[:, None]]
                valid = (dest >= 0).all(1)
                if valid.any():
                    with torch.no_grad():
                        embedding = target(x[dest[valid]])
                    loss = loss + weight * prediction_loss(
                        model, z[valid], h[valid], embedding
                    )
                    count += int(valid.sum())
            opt.zero_grad(set_to_none=True)
            loss.backward()
            clip_grad_norm_(model.parameters(), 1.5, error_if_nonfinite=True)
            opt.step()
            if weight:
                ema(model.body, target, 0.99)
            total += float(loss.detach()) * len(batch)
        stats = dict(
            epoch=e + 1,
            visits=len(selected),
            loss=total / len(selected),
            future_pairs=count,
        )
        log.append(stats)
        print(seed, weight, stats, flush=True)
    return model.eval(), log


@torch.no_grad()
def predict(d, models):
    # The first axis is the root. The two subsequent axes are horizon and arm.
    q = torch.from_numpy(d["queries"]).long()
    mask = (q >= 0).all(2)
    ids = q[mask]
    guide = d["guide"][ids]
    scores = {"guide": (guide[:, 1] - guide[:, 0])}
    for name, nets in models.items():
        values = []
        for net in nets:
            z = torch.cat([net.body(x) for x in d["x"].split(2048)])
            logits, _ = net.joint(z[ids], guide)
            values.append(advantage(logits))
        scores[name] = torch.stack(values).mean(0)
    output = {}
    for name, v in scores.items():
        if not v.isfinite().all() or (v.abs() > 1).any():
            raise ValueError("invalid probability difference")
        a = np.full(mask.shape, np.nan)
        a[mask.numpy()] = v.numpy()
        output[name] = a
    return output, mask.numpy()


def summarize(d, pred, mask):
    same = mask.all(1)
    if not same.any() or (mask[:, 1] & ~mask[:, 0]).any():
        raise ValueError("expected nested turn boundaries")
    result = {}
    for k, ix, h in (
        ("average", same, None),
        ("near", mask[:, 0], 0),
        ("far", mask[:, 1], 1),
    ):
        data = {n: a[ix].mean(1) if h is None else a[ix, h] for n, a in pred.items()}
        y = d["outcome"][ix]
        group = d["group"][ix]
        part = dict(
            decisions=len(y),
            deals=len(np.unique(d["root_deal"][ix])),
            matchups=len(np.unique(group)),
            rescues=int((y == 1).sum()),
            harms=int((y == -1).sum()),
        )
        for n, v in data.items():
            part[n] = evaluate(y, v, data["guide"], group)
        compare = evaluate(y, data["jepa"], data["supervised"], group)
        part["jepa_minus_supervised"] = dict(
            mse=compare["mse_difference"],
            mse95=compare["difference95"],
            net=compare["net_vs_guide"],
            net95=compare["net_vs_guide95"],
        )
        result[k] = part
        print(
            k,
            [(n, round(part[n]["mse"], 6), part[n]["net"]) for n in pred],
            part["jepa_minus_supervised"],
            flush=True,
        )
    return result


def run(root, folder, out, register_only):
    torch.set_num_threads(1)
    spec = register(root, folder, out)
    if register_only:
        print("Registered", digest(out / "settings.json"))
        return
    manifest(
        out / "dataset",
        dict(data=digest(folder / "result.json"), plan=digest(out / "settings.json")),
    )
    guide = Guide(root)
    d = read(folder, 0, SPLIT, guide)
    print("Fit", len(d["x"]), len(d["pairs"]), len(buckets(d)), flush=True)
    models = {}
    weights = {}
    for name, weight in ARMS.items():
        models[name] = []
        for seed in SEEDS:
            path = out / f"{name}-{seed}.pt"
            if not path.exists():
                m, history = fit(d, weight, seed)
                tmp = path.with_suffix(".tmp")
                torch.save(
                    dict(
                        spec=spec,
                        history=history,
                        arm=name,
                        seed=seed,
                        net=m.state_dict(),
                    ),
                    tmp,
                )
                tmp.replace(path)
            state = torch.load(path, map_location="cpu", weights_only=True)
            if (
                state["spec"] != spec
                or state["seed"] != seed
                or state["arm"] != name
                or len(state["history"]) != EPOCHS
            ):
                raise ValueError("unexpected checkpoint")
            net = Joint(d["x"].shape[1])
            net.load_state_dict(state["net"])
            models[name].append(net.eval())
            weights[path.name] = digest(path)
    del d
    manifest(out / "weights", weights)
    check = read(folder, SPLIT, LIMIT, guide)
    pred, mask = predict(check, models)
    target = out / "predictions.npz"
    np.savez(
        target,
        **pred,
        mask=mask,
        **{
            k: check[k]
            for k in ("outcome", "root_deal", "root_turn", "root_seat", "group")
        },
    )
    result = dict(
        plan=digest(out / "settings.json"),
        weights=weights,
        predictions=digest(target),
        results=summarize(check, pred, mask),
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--register", dest="register_only", action="store_true")
    run(**vars(parser.parse_args()))
