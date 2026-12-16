"""Train a symmetric preference model on matched terminal counterfactuals."""

from collections import Counter, defaultdict
import argparse
import csv
import json
from pathlib import Path

import numpy as np
import torch

from jepa_advantage import (
    Features,
    Forest,
    describe,
    matrix,
    pack,
    points,
    ranking,
    records,
    summary,
    write_decisions,
)
from jepa_features import digest
from jepa_intervene import alternatives
from jepa_worlds import fingerprint, measure, read, selected
from volume import draws


def swap(x):
    """Reverse the comparison without changing the observation or menu."""
    if x.ndim != 2 or x.shape[1] != 114:
        raise ValueError("unexpected pair features")
    return np.column_stack(
        (
            x[:, :52],
            x[:, 78:104],
            x[:, 52:78],
            -x[:, 104:110],
            x[:, 110:112],
            x[:, 113],
            x[:, 112],
        )
    )


def design(x, full):
    d = np.concatenate((x, swap(x)))
    if full:
        return d
    # Omit all JEPA/critic/dynamics channels for the control.
    return d[:, np.r_[0:51, 52:105]]


def score(model, x, full=True):
    forward, back = np.split(model.predict(design(x, full)), 2)
    return (forward + back[:, ::-1]) / 2


def paired_targets(gains):
    a = np.asarray(gains, dtype=float)
    if not len(a) or not np.isfinite(a).all() or (np.abs(a) > 1).any():
        raise ValueError("invalid score")
    return np.array([np.maximum(0, a).mean(), np.maximum(0, -a).mean()])


def fit(x, y, full=True):
    from sklearn.ensemble import ExtraTreesRegressor

    model = ExtraTreesRegressor(
        n_estimators=192,
        min_samples_leaf=6,
        max_depth=9,
        max_features=0.35,
        random_state=115,
        n_jobs=1,
    )
    return model.fit(design(x, full), np.concatenate((y, y[:, ::-1])))


def checked_gains(row, attempts):
    if len({a["salt"] for a in attempts}) != len(attempts):
        raise ValueError("duplicate world")
    for a in attempts:
        if "rejected" in a:
            if "ends" in a or "gain" in a:
                raise ValueError("rejected label")
            continue
        u, v = a["ends"]
        if "winner" in u and "winner" in v:
            value = points(v["winner"], row["actor"]) - points(
                u["winner"], row["actor"]
            )
            if value != a["gain"]:
                raise ValueError("label mismatch")
            yield value
        elif "gain" in a:
            raise ValueError("partial label")


def labels(source, w, rows, dest):
    extra = {}
    groups = defaultdict(Counter)
    names = ["unknown"] + json.loads(Path("names.json").read_text())
    log = []
    for sub in ("train", "supplement"):
        folder = w / sub
        cfg = json.loads((folder / "settings.json").read_text())
        if any(digest(f) != sha for f, sha in cfg["checksums"].items()):
            raise ValueError("changed inputs")
        chosen = selected(source, sub == "supplement")
        if cfg["rows"] != len(chosen):
            raise ValueError("sampled roots")
        for i, r in enumerate(chosen):
            d = read(folder / f"{i:04}.json.gz")
            key = r["seed"], r["i"]
            if (
                key in extra
                or (d["seed"], d["i"]) != key
                or d["obs"] != fingerprint(r)
                or any(r[k] != d[k] for k in ("alt", "base", "pair"))
                or r["gain"] != d["original_gain"]
            ):
                raise ValueError("misaligned root")
            a = d["attempts"]
            gains = list(checked_gains(r, a))
            extra[key] = gains
            m = measure(a)
            c = groups[str(r["gain"])]
            c.update(m)
            c["decisions"] += 1
            c["covered"] += int(bool(gains))
            c["positive"] += int(sum(gains) > 0)
            c["negative"] += int(sum(gains) < 0)
            log.append(
                dict(
                    group=sub,
                    index=i,
                    seed=r["seed"],
                    prompt=r["i"],
                    turn=r["turn"],
                    seat=r["actor"],
                    ask=r["ask"],
                    teacher=describe(r, r["base"], names),
                    alternative=describe(r, r["alt"], names),
                    original_gain=r["gain"],
                    **{
                        k: m[k]
                        for k in (
                            "help",
                            "harm",
                            "same",
                            "net",
                            "rejected",
                            "failed",
                            "censored",
                            "complete",
                        )
                    },
                )
            )
    with (dest / "resampled.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(log[0]))
        writer.writeheader()
        writer.writerows(log)
    y = np.stack(
        [paired_targets([r["gain"], *extra.get((r["seed"], r["i"]), [])]) for r in rows]
    )
    return y, dict(groups)


def choose_threshold(x, y, rows):
    # Fix coverage using only cross-fitted training estimates. No validation tuning.
    groups = draws()
    folds = np.array([groups.index(tuple(r["pair"])) % 6 for r in rows])
    cross = np.empty((len(x), 2))
    for fold in np.unique(folds):
        mask = folds == fold
        cross[mask] = score(fit(x[~mask], y[~mask]), x[mask])
    threshold = max(0.005, float(np.quantile(cross[:, 0] - cross[:, 1], 0.85)))
    return threshold, cross


def train(source, validation, previous, w):
    out = w / "fit"
    out.mkdir(exist_ok=True)
    rows, _ = records(source)
    va, _ = records(validation)
    if {r["seed"] for r in rows} & {r["seed"] for r in va}:
        raise ValueError("overlap")
    ck = torch.load(previous, map_location="cpu", weights_only=True)
    if ck.get("schema") != 1:
        raise ValueError("expected frozen compact features")
    extract = Features(ck)
    x = matrix(extract, rows)
    y, stats = labels(source, w, rows, out)
    threshold, cross = choose_threshold(x, y, rows)
    model = fit(x, y)
    ck.update(pack(model))
    ck.update(schema=2, threshold=threshold, first_turn=4)
    dest = out / "paired.adv2"
    if dest.exists():
        raise ValueError("use a new experiment directory")
    torch.save(ck, dest)
    z = matrix(extract, va)
    pred = score(Forest(ck), z)
    np.testing.assert_allclose(pred, score(model, z), atol=1e-10)
    single = np.stack([paired_targets([r["gain"]]) for r in rows])
    controls = {
        "paired": pred,
        "without_repeats": score(fit(x, single), z),
        "without_predictive_features": score(fit(x, y, False), z, False),
    }
    g = np.array([r["gain"] for r in va])
    report = dict(
        sha256=digest(dest),
        previous=digest(previous),
        training=len(rows),
        validation=len(va),
        resampling=stats,
        threshold=threshold,
        validation_rank={k: ranking(v[:, 0] - v[:, 1], g) for k, v in controls.items()},
        sampled=summary(va, pred, threshold)["all"],
    )
    write_decisions(out / "out_of_fold.csv", rows, cross, threshold)
    write_decisions(out / "validation.csv", va, pred, threshold)
    (out / "metrics.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


class Paired:
    def __init__(self, path):
        ck = torch.load(path, map_location="cpu", weights_only=True)
        if ck["schema"] != 2 or not 0 < ck["threshold"] <= 1:
            raise ValueError("wrong policy")
        self.features = Features(ck)
        self.model = Forest(ck)
        self.margin = ck["threshold"]
        self.first = ck["first_turn"]
        self.names = ["unknown"] + json.loads(Path("names.json").read_text())

    def estimates(self, r, options, prev=None):
        return score(self.model, self.features.compare(r["x"], r["base"], options))

    def propose(self, r, prev=None):
        if "truth" in r:
            raise ValueError("hidden labels")
        if r["turn"] < self.first:
            return
        options = alternatives(r)
        if not options:
            return
        p = self.estimates(r, options, prev)
        gain = p[:, 0] - p[:, 1]
        j = int(gain.argmax())
        if gain[j] < self.margin:
            return
        move = options[j]
        return dict(
            actor=r["actor"],
            turn=r["turn"],
            ask=r["ask"],
            base=r["base"],
            choice=move,
            original=describe(r, r["base"], self.names),
            alternative=describe(r, move, self.names),
            observation=fingerprint(r),
            estimate=float(gain[j]),
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ("source", "validation", "previous", "w"):
        p.add_argument(key, type=Path)
    train(**vars(p.parse_args()))
