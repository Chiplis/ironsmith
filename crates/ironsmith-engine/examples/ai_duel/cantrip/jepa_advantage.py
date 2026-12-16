"""Learn when a single legal deviation from frozen v115 improves the game result."""

import argparse
import csv
from collections import Counter, defaultdict
import gzip
import hashlib
import json
from pathlib import Path
import threading

import numpy as np
import torch

from jepa_features import BASE, digest, restore, unpack, encode, vocabulary_hash, model
from jepa_policy import Planner
from jepa_critic import Critic
from jepa_effects import Dynamics
from jepa_intervene import alternatives, MODE
from volume import draws


def points(winner, seat):
    if winner not in (0, 1, None) or seat not in (0, 1):
        raise ValueError("invalid end or seat")
    return 0.5 if winner is None else float(winner == seat)


def records(folder):
    cfg = json.loads((folder / "settings.json").read_text())
    if cfg["mode"] != MODE or any(
        digest(f) != sha for f, sha in cfg["checksums"].items()
    ):
        raise ValueError("changed training source")
    stats = Counter()
    rows = []
    panel = draws()
    for i in range(cfg["count"]):
        with gzip.open(folder / f"{i:04}.json.gz") as f:
            game = json.load(f)
        if (
            game["seed"] != cfg["seed"] + 101 * i
            or tuple(game["pair"]) != panel[i % len(panel)]
        ):
            raise ValueError("deal mismatch")
        stats["deals"] += 1
        if "error" in game["teacher"]:
            stats["failed_teacher"] += 1
            continue
        seen = set()
        for r in game["rows"]:
            if r["i"] in seen or r["alt"] not in alternatives(r):
                raise ValueError("duplicate or illegal intervention")
            seen.add(r["i"])
            if "error" in r["end"]:
                stats["failed_alt"] += 1
                continue
            gain = points(r["end"]["winner"], r["actor"]) - points(
                game["teacher"]["winner"], r["actor"]
            )
            rows.append(
                dict(
                    **r,
                    seed=game["seed"],
                    pair=game["pair"],
                    gain=gain,
                    teacher_winner=game["teacher"]["winner"],
                )
            )
    return sorted(rows, key=lambda r: (r["seed"], r["i"])), dict(stats)


def weights(compact, critic, effect):
    c, k, e = [
        torch.load(f, weights_only=True, map_location="cpu")
        for f in (compact, critic, effect)
    ]
    base = digest(BASE)
    if (
        not c["compact"]
        or c["vocab"] != vocabulary_hash()
        or c["base"] != base
        or k["base"] != base
        or e["net"] != base
        or e["critic"] != digest(critic)
    ):
        raise ValueError("incompatible frozen models")
    return dict(
        base=base,
        vocab=c["vocab"],
        teacher=digest("v115.json"),
        planner=c["net"],
        critic=k["net"],
        effect=e["model"],
    )


class Features:
    """The two branches' observed futures are never policy inputs."""

    def __init__(self, ck):
        if (
            ck["teacher"] != digest("v115.json")
            or ck["base"] != digest(BASE)
            or ck["vocab"] != vocabulary_hash()
        ):
            raise ValueError("wrong teacher or vocabulary")
        self.base = restore(BASE).eval()
        self.planner = Planner(width=64, compact=True)
        self.critic = Critic()
        self.effect = Dynamics()
        for key in ("planner", "critic", "effect"):
            net = getattr(self, key)
            net.load_state_dict(ck[key])
            net.eval().requires_grad_(False)

    @torch.inference_mode()
    def compare(self, x, base, options):
        raw = bytes.fromhex(x)
        data = unpack([raw])
        if raw[4] != data["legal"].sum() or not data["legal"][0, raw[3] : raw[2]].all():
            raise ValueError("invalid action mask")
        f = encode(self.base, data)
        state = torch.from_numpy(f["state"])
        opts = torch.from_numpy(f["option"])[None]
        card = self.base.table[f["card"]][None]
        prior = torch.from_numpy(f["prior"])[None]
        logits, eff, goal = self.planner(state, opts, card, prior)
        action = torch.cat([opts, card], -1)
        v, q, _, _ = self.critic(state, action)
        pred = self.effect(state, action)
        change = self.critic.head[-1].weight @ pred[0].T
        alignment = (eff * goal[:, None]).sum(-1)[0]
        features = state[0, 128:178].tolist()

        def describe(index):
            t = raw[3] + index
            cat = data["cats"][0, t]
            row = [float(cat[7]), float(cat[8])]
            for j in data["ptrs"][0, t, :2]:
                if j == 255:
                    row.extend([0.0] * 12)
                    continue
                nums = data["nums"][0, j]
                row.extend(
                    [
                        float(data["kind"][0, j]),
                        float(data["cats"][0, j, 2]),
                        *nums[[0, 1, 3, 5, 6, 7, 8, 69, 76, 80]].tolist(),
                    ]
                )
            return row

        fixed = features + [float(raw[4]), float(v.sigmoid()[0])] + describe(base)
        candidates = []
        for alt in options:
            delta = [float(y[0, alt] - y[0, base]) for y in (prior, logits, q, change)]
            delta.extend((alignment[alt] - alignment[base]).tolist())
            delta.extend((1 - (eff[0, base] * eff[0, alt]).sum(-1)).tolist())
            delta.extend(
                [float(logits.softmax(-1)[0, base]), float(logits.softmax(-1)[0, alt])]
            )
            candidates.append(fixed + describe(alt) + delta)
        x = np.asarray(candidates, dtype=np.float32)
        if not np.isfinite(x).all():
            raise ValueError("invalid features")
        return x


def fit_forest(x, y, seed):
    from sklearn.ensemble import ExtraTreesRegressor

    # Separate probabilities of improving and damaging a result, including draws.
    target = np.stack([np.maximum(y, 0), np.maximum(-y, 0)], 1)
    return ExtraTreesRegressor(
        n_estimators=192,
        min_samples_leaf=6,
        max_depth=9,
        max_features=0.35,
        random_state=seed,
        n_jobs=1,
    ).fit(x, target)


def pack(model):
    """Store only numerical tree data. No pickled sklearn code at inference."""
    starts = []
    nodes = []
    for e in model.estimators_:
        t = e.tree_
        start = sum(len(n) for n in nodes)
        starts.append(start)
        nodes.append(
            np.column_stack(
                [
                    t.children_left + start,
                    t.children_right + start,
                    t.feature,
                    t.threshold,
                    t.value[:, :, 0],
                ]
            )
        )
    return dict(
        starts=torch.tensor(starts), nodes=torch.from_numpy(np.concatenate(nodes))
    )


class Forest:
    def __init__(self, ck):
        self.starts = ck["starts"].numpy()
        self.nodes = ck["nodes"].numpy()

    def predict(self, x):
        indices = np.broadcast_to(self.starts, (len(x), len(self.starts))).copy()
        for _ in range(11):
            node = self.nodes[indices]
            f = node[:, :, 2].astype(int)
            live = f >= 0
            if not live.any():
                return node[:, :, 4:6].mean(1)
            test = x[np.arange(len(x))[:, None], f.clip(min=0)] <= node[:, :, 3]
            indices = np.where(
                live, np.where(test, node[:, :, 0], node[:, :, 1]), indices
            ).astype(int)
        raise ValueError("tree depth exceeded")


def summary(rows, pred, threshold):
    # One observed alternative at each sampled root. This is a diagnostic,
    # since gameplay considers all supported alternatives in chronological order.
    counts = defaultdict(Counter)
    picked = set()
    for r, (positive, negative) in zip(rows, pred, strict=True):
        sign = "help" if r["gain"] > 0 else "harm" if r["gain"] < 0 else "same"
        key = (r["seed"], r["actor"])
        take = key not in picked and positive - negative >= threshold
        if take:
            picked.add(key)
        for group in ("all", r["ask"]):
            counts[group][sign] += 1
            counts[group]["net"] += r["gain"]
            if take:
                counts[group]["selected_" + sign] += 1
                counts[group]["selected_net"] += r["gain"]
    return counts


def describe(r, pick, names):
    x = bytes.fromhex(r["x"])
    d = unpack([x])
    t = x[3] + pick
    tok, action = d["cats"][0, t, 7:9]
    name = (
        model.LAYOUT["actions"][action - 1] if action else model.LAYOUT["toks"][tok - 1]
    )
    refs = []
    for ptr in d["ptrs"][0, t, :2]:
        if ptr == 255:
            continue
        if d["kind"][0, ptr] == 2:
            refs.append("self" if d["nums"][0, ptr, 18] else "opponent")
        else:
            refs.append(names[d["card"][0, ptr]])
    return " ".join([name, *refs])


def write_decisions(path, rows, pred, threshold):
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    picked = set()
    with path.open("w", newline="") as f:
        w = csv.writer(f)
        w.writerow(
            [
                "seed",
                "decks",
                "prompt_index",
                "turn",
                "seat",
                "prompt",
                "v115",
                "alternative",
                "v115_winner",
                "alternative_winner",
                "gain",
                "estimate",
                "selected",
            ]
        )
        for r, (helped, harmed) in zip(rows, pred, strict=True):
            key = r["seed"], r["actor"]
            take = key not in picked and helped - harmed >= threshold
            if take:
                picked.add(key)
            w.writerow(
                [
                    r["seed"],
                    r["pair"],
                    r["i"],
                    r["turn"],
                    r["actor"],
                    r["ask"],
                    describe(r, r["base"], names),
                    describe(r, r["alt"], names),
                    r["teacher_winner"],
                    r["end"]["winner"],
                    r["gain"],
                    helped - harmed,
                    int(take),
                ]
            )


def matrix(extractor, rows):
    return np.stack([extractor.compare(r["x"], r["base"], [r["alt"]])[0] for r in rows])


def train(fit, compact, critic, effect, out):
    torch.set_num_threads(1)
    tr, meta = records(fit)
    ck = weights(compact, critic, effect)
    extractor = Features(ck)
    x = matrix(extractor, tr)
    y = np.array([r["gain"] for r in tr])
    # Keep both shuffles of a training deck pairing together in cross-fitting.
    panel = draws()
    group = np.array([panel.index(tuple(r["pair"])) % 6 for r in tr])
    oof = np.empty((len(tr), 2))
    for j in np.unique(group):
        mask = group == j
        oof[mask] = fit_forest(x[~mask], y[~mask], 115 + int(j)).predict(x[mask])
    grid = {t: summary(tr, oof, t) for t in [0.01, 0.025, 0.05, 0.075, 0.10]}
    supported = [
        t
        for t, c in grid.items()
        if sum(c["all"]["selected_" + s] for s in ("help", "same", "harm")) >= 12
    ]
    threshold = max(
        supported or [min(grid)],
        key=lambda t: (
            grid[t]["all"]["selected_net"],
            -grid[t]["all"]["selected_harm"],
            -t,
        ),
    )
    model = fit_forest(x, y, 115)
    ck.update(pack(model))
    ck["threshold"] = threshold
    ck["schema"] = 1
    np.testing.assert_allclose(Forest(ck).predict(x), model.predict(x), atol=1.0e-10)
    out.mkdir(parents=True, exist_ok=False)
    policy = out / "policy.adv"
    torch.save(ck, policy)
    report = dict(
        training=meta,
        seeds=sorted({r["seed"] for r in tr}),
        grid=grid,
        threshold=threshold,
        sha256=digest(policy),
    )
    write_decisions(out / "training.csv", tr, oof, threshold)
    (out / "metrics.json").write_text(json.dumps(report, indent=2))
    print(threshold, grid[threshold]["all"])


def validate(validation, out):
    torch.set_num_threads(1)
    meta = json.loads((out / "metrics.json").read_text())
    policy = out / "policy.adv"
    if digest(policy) != meta["sha256"]:
        raise ValueError("changed policy")
    va, valid_meta = records(validation)
    if set(meta["seeds"]) & {r["seed"] for r in va}:
        raise ValueError("duplicate deals")
    ck = torch.load(policy, weights_only=True, map_location="cpu")
    pred = Forest(ck).predict(matrix(Features(ck), va))
    heldout = summary(va, pred, ck["threshold"])
    write_decisions(out / "validation.csv", va, pred, ck["threshold"])
    (out / "validation.json").write_text(
        json.dumps(
            dict(validation=valid_meta, heldout=heldout, sha256=meta["sha256"]),
            indent=2,
        )
    )
    print(valid_meta, heldout["all"])


def ranking(scores, gains):
    """Probability of ranking the more favorable outcome higher, ties split."""
    sign = np.sign(gains)
    result = {}
    for label, a, b in (
        ("help_vs_harm", 1, -1),
        ("help_vs_same", 1, 0),
        ("same_vs_harm", 0, -1),
    ):
        gap = scores[sign == a, None] - scores[sign == b]
        result[label] = (
            float((gap > 0).mean() + (gap == 0).mean() / 2) if gap.size else None
        )
    return result


def ablate(fit, validation, out):
    """Compare rankings on identical held-out alternatives without retuning."""
    meta = json.loads((out / "metrics.json").read_text())
    policy = out / "policy.adv"
    if digest(policy) != meta["sha256"]:
        raise ValueError("changed policy")
    tr, _ = records(fit)
    va, _ = records(validation)
    if set(meta["seeds"]) != {r["seed"] for r in tr} or set(meta["seeds"]) & {
        r["seed"] for r in va
    }:
        raise ValueError("mismatched or duplicate deals")
    ck = torch.load(policy, weights_only=True, map_location="cpu")
    extractor = Features(ck)
    x, z = matrix(extractor, tr), matrix(extractor, va)
    train_gain, gain = (np.array([r["gain"] for r in rows]) for rows in (tr, va))
    # Schema 1. Keep board, option count, both 26-field descriptors and
    # v125's logit difference. Drop the critic value at 51 and all other deltas.
    if ck["schema"] != 1 or x.shape[1] <= 105:
        raise ValueError("wrong feature layout")
    keep = np.r_[0:51, 52:105]
    control = fit_forest(x[:, keep], train_gain, 115).predict(z[:, keep])
    full = Forest(ck).predict(z)
    np.testing.assert_allclose(
        fit_forest(x, train_gain, 115).predict(z), full, atol=1e-10
    )
    report = dict(
        sha256=meta["sha256"],
        validation_rows=len(va),
        full=ranking(full[:, 0] - full[:, 1], gain),
        without_predictive_features=ranking(control[:, 0] - control[:, 1], gain),
    )
    (out / "ranking.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


class Challenger:
    """One override per seat per game, followed by the frozen v115 policy."""

    compact = True

    def __init__(self, path):
        ck = torch.load(path, map_location="cpu", weights_only=True)
        if ck["schema"] != 1 or not 0 < ck["threshold"] <= 1:
            raise ValueError("bad gate")
        self.extract = Features(ck)
        self.forest = Forest(ck)
        self.names = ["unknown"] + json.loads(Path("names.json").read_text())
        self.threshold = ck["threshold"]
        self.local = threading.local()

    def new_game(self):
        self.local.override = None

    def decide(self, r):
        if "truth" in r:
            raise ValueError("hidden labels")
        base = r["base"]
        if self.local.override is not None or r["turn"] < 2:
            return base
        moves = alternatives(r)
        if not moves:
            return base
        predictions = self.forest.predict(self.extract.compare(r["x"], base, moves))
        gain = predictions[:, 0] - predictions[:, 1]
        idx = int(gain.argmax())
        if gain[idx] < self.threshold:
            return base
        self.local.override = dict(
            actor=r["actor"],
            turn=r["turn"],
            ask=r["ask"],
            base=base,
            choice=moves[idx],
            original=describe(r, base, self.names),
            alternative=describe(r, moves[idx], self.names),
            estimated_gain=float(gain[idx]),
            observation=hashlib.sha256(bytes.fromhex(r["x"])).hexdigest(),
        )
        return moves[idx]

    def __call__(self, rows):
        if len(rows) != 1:
            raise ValueError("requires one live decision")
        r = rows[0]
        p = np.zeros(bytes.fromhex(r["x"])[4])
        p[self.decide(r)] = 1.0
        return [(None, p, None)]


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    modes = p.add_subparsers(required=True)
    for fn, args in (
        (train, ("fit", "compact", "critic", "effect", "out")),
        (validate, ("validation", "out")),
        (ablate, ("fit", "validation", "out")),
    ):
        sub = modes.add_parser(fn.__name__)
        sub.set_defaults(fn=fn)
        for name in args:
            sub.add_argument(name, type=Path)
    opts = vars(p.parse_args())
    opts.pop("fn")(**opts)
