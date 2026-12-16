"""Learn whether a v115 intervention helps, conditional on changing the winner."""

import argparse
import csv
import json
from functools import lru_cache
from pathlib import Path

import numpy as np

from jepa_campaign import settings
from jepa_features import digest
from jepa_worlds import read


def family(name):
    return name.split()[0]


def features(probe):
    """Public search evidence only. Never encode a card, deal, deck, format or seat."""
    pick = probe["choices"].index(probe["chosen"])
    if pick == 0:
        raise ValueError("expected a deviation")
    v = np.asarray([s["values"] for s in probe["trials"] if "values" in s])
    if (
        v.ndim != 2
        or len(v) < 2
        or v.shape[1] != len(probe["choices"])
        or not np.isfinite(v).all()
        or v.min() < 0
        or v.max() > 1
    ):
        raise ValueError("bad paired values")
    old = family(probe["names"][0])
    new = family(probe["names"][pick])
    t = probe["turn"]
    horizon = probe.get("horizon", 0)
    depth = max(horizon) if isinstance(horizon, list) else horizon
    base = v[:, 0]
    gain = v[:, pick] - base
    x = np.asarray(
        [
            1.0,
            t <= 3,
            t >= 11,
            t >= 17,
            old == "PlayLand",
            old == "CastSpell",
            old == "Pass",
            old == "ActivateAbility",
            new == "CastSpell",
            new == "ActivateAbility",
            new == "Pass",
            old == "Stay",
            old == "Attack",
            old == "Block",
            old == "NoBlock",
            probe["ask"] == "May",
            probe["ask"] == "ChooseTarget",
            probe["ask"] == "ChooseCards",
            probe["ask"] == "ChooseModes",
            depth == 0,
            depth >= 2,
            "screen" in probe,
            "follow" in probe,
            len(probe["choices"]) >= 4,
            base.mean() < 0.25,
            base.mean() > 0.75,
            base.std() > 0.1,
            gain.min() < 0.02,
            gain.min() >= 0.05,
            gain.mean() >= 0.12,
            gain.min() >= 0.12,
            gain.std() > 0.08,
            np.any(v[:, pick] == 1),
            np.any(base == 0),
            (t <= 5 and old == "PlayLand"),
            (old == "Pass" and new == "ActivateAbility"),
            (old == "CastSpell" and new == "CastSpell"),
        ],
        dtype=float,
    )
    return x


def fit(x, y, deal):
    """Regularized logistic regression on flips, downweighting repeated deals."""
    keep = y != 0
    x = x[keep]
    label = (y[keep] > 0).astype(float)
    groups = deal[keep]
    if len(set(label)) != 2:
        raise ValueError("insufficient outcome reversals")
    _, inverse, count = np.unique(groups, return_inverse=True, return_counts=True)
    w = count[inverse] ** (-0.5)
    w /= w.mean()
    ridge = np.eye(x.shape[1]) * 3.0
    ridge[0, 0] = 0.25
    coef = np.zeros(x.shape[1])
    for _ in range(20):
        pred = logistic(x @ coef)
        grad = x.T @ (w * (pred - label)) + ridge @ coef
        hess = (x.T * (w * pred * (1 - pred))) @ x + ridge
        step = np.linalg.solve(hess, grad)
        coef -= step
        if np.linalg.norm(step) < 1.0e-8:
            break
    return coef


def logistic(z):
    return 1.0 / (1.0 + np.exp(-np.clip(z, -25, 25)))


def crossfit(x, y, deal):
    """Both seats, all policies and all continuations of a deal share its fold."""
    pred = np.zeros(len(y))
    for fold in range(6):
        test = (deal % 6) == fold
        if not test.any():
            raise ValueError("incomplete folds")
        coef = fit(x[~test], y[~test], deal[~test])
        pred[test] = logistic(x[test] @ coef)
    return pred


def summary(y, mask):
    return dict(
        total=int(mask.sum()),
        rescues=int((y[mask] > 0).sum()),
        harms=int((y[mask] < 0).sum()),
        net=float(y[mask].sum()),
    )


def dataset(root, folder):
    from jepa_forks import identify

    training = root / "dev" / "settings.json"
    cfg = json.loads((folder / "settings.json").read_text())
    plan = settings("development")
    if cfg["schedule"] != digest(training) or json.loads(training.read_text()) != plan:
        raise ValueError("requires development labels")
    for name, manifest, results in cfg["sources"]:
        f = root / name
        if (
            digest(f / "settings.json") != manifest
            or digest(f / "games.csv") != results
            or json.loads((f / "settings.json").read_text())["schedule"]
            != cfg["schedule"]
        ):
            raise ValueError("changed source")
    by_seed = {g["seed"]: i for i, g in enumerate(plan["games"])}
    players = {s[0] for s in cfg["sources"]}

    @lru_cache(maxsize=32)
    def load(key, i, seat):
        return read(root / key / f"{i:03}-{seat}.json.gz")

    rows = []
    seen = set()
    with (folder / "changes.csv").open() as f:
        for r in csv.DictReader(f):
            source = r["source"]
            seat = int(r["seat"])
            i = by_seed[int(r["seed"])]
            n = int(r["number"])
            if source not in players or seat not in [0, 1] or n < 1:
                raise ValueError("unexpected source")
            data = load(source, i, seat)
            g = plan["games"][i]
            key = identify(g, seat, data["changes"][:n])
            if (
                data["seed"] != g["seed"]
                or data["seat"] != seat
                or data.get("matchup", g) != g
                or key != r["prefix"]
                or key in seen
                or identify(g, seat, data["changes"][: n - 1]) != r["parent"]
            ):
                raise ValueError("wrong prefix")
            seen.add(key)
            if not r["gain"]:
                continue
            if r["prior_error"] or r["error"]:
                raise ValueError("censored game labeled")
            m = data["changes"][n - 1]
            p = next(p for p in data["probes"] if p["index"] == m["index"])
            if m["choice"] != p["chosen"] or m["observation"] != p["observation"]:
                raise ValueError("changed proposal")
            rows.append((features(p), float(r["gain"]), i))
    if len(seen) != json.loads((folder / "result.json").read_text())["unique"]:
        raise ValueError("missing prefix")
    return tuple(np.asarray(a) for a in zip(*rows))


def train(root, folder):
    x, y, groups = dataset(root, folder)
    pred = crossfit(x, y, groups)
    flip = y != 0
    report = dict(
        all=summary(y, np.ones(len(y), dtype=bool)),
        accepted=summary(y, pred >= 0.5),
        rejected=summary(y, pred < 0.5),
        deals=len(set(groups.tolist())),
        brier=float(np.mean((pred[flip] - (y[flip] > 0)) ** 2)),
        code=digest(__file__),
        teacher=digest("v115.json"),
        schedule=digest(root / "dev" / "settings.json"),
        data=digest(folder / "changes.csv"),
        schema=1,
    )
    print(report, flush=True)
    report["coef"] = fit(x, y, groups).tolist()
    (root / "gate.json").write_text(json.dumps(report, indent=2) + "\n")


class Gate:
    def __init__(self, root):
        state = json.loads((root / "gate.json").read_text())
        if (
            state["schema"] != 1
            or state["teacher"] != digest("v115.json")
            or state["code"] != digest(__file__)
            or state["schedule"] != digest(root / "dev" / "settings.json")
        ):
            raise ValueError("unverified gate")
        self.coef = np.asarray(state["coef"])
        if not np.isfinite(self.coef).all():
            raise ValueError("invalid weights")

    def __call__(self, probe):
        return float(logistic(features(probe) @ self.coef))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("folder", type=Path)
    train(**vars(p.parse_args()))
