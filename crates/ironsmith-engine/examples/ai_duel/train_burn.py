"""Learn the change in a Burn pilot's final win probability from paired games."""

from pathlib import Path
from collections import Counter
import argparse, json, math
import numpy as np
from burn_rollouts import schedule
from outcome_games import digest, verify, fork_indices

WIDTH = 24
SCHEMA = "ironsmith-burn-delta-v1"
MARGIN = 0.07


def check_game(game, seed, probe):
    if (
        game["seed"] != seed
        or game["probe"] != probe
        or type(game["winner"]) != int
        or game["winner"] not in [0, 1]
    ):
        raise ValueError("game identity or outcome mismatch")
    for index, menu in enumerate(game["menus"], 1):
        x = menu["row"]
        if (
            menu["p"] != seed % 2
            or menu["kind"] not in ("burn_target", "burn_discard")
            or menu["alt"] != (index == probe)
            or len(x) != WIDTH
            or any(not math.isfinite(v) or abs(v) > 3 for v in x)
        ):
            raise ValueError("bad Burn decision")
        if menu["kind"] == "burn_discard":
            if x[12] != 1 or any(x[19:]):
                raise ValueError("discard observation mismatch")
        elif any(x[12:19]) or x[19] not in [-1, 1]:
            raise ValueError("target observation mismatch")
    if probe > len(game["menus"]):
        raise ValueError("unreached intervention")


def read(pool, model, log, binary_sha, blocks=2, limit=4):
    jobs = schedule(json.loads(pool.read_bytes()), blocks)
    pending = {seed: [i, j] for i, j, seeds in jobs for seed in seeds}
    expected = dict(pool=digest(pool), model=digest(model), binary=binary_sha)
    records = []
    counts = Counter()
    with log.open() as f:
        for r in map(json.loads, f):
            base = r["base"]
            seed = base["seed"]
            if (
                r["meta"] != expected
                or r["pair"] != pending.pop(seed, None)
                or base["error"]
            ):
                raise ValueError("duplicate or mismatched training game")
            check_game(base, seed, 0)
            counts["deals"] += 1
            ids = fork_indices(base["menus"], limit, seed)
            if ids != [b["probe"] for b in r["branches"]]:
                raise ValueError("missing or unexpected intervention")
            for b in r["branches"]:
                counts["branches"] += 1
                check_game(b, seed, b["probe"])
                why = verify(base, dict(b, error=None), b["probe"])
                if why != b["error"]:
                    raise ValueError("inconsistent replay audit")
                if why:
                    counts["excluded"] += 1
                    continue
                m = base["menus"][b["probe"] - 1]
                p = m["p"]
                y = int(b["winner"] == p) - int(base["winner"] == p)
                counts[
                    m["kind"]
                    + ("_better" if y == 1 else "_worse" if y == -1 else "_same")
                ] += 1
                records.append((r["pair"][0], seed, b["probe"], m["row"], y))
    if pending:
        raise ValueError("incomplete training schedule")
    records.sort()
    return (
        np.array([v[0] for v in records]),
        np.array([v[3] for v in records]),
        np.array([v[4] for v in records]),
        counts,
    )


def fit(x, y):
    # Small outcome head, full-batch Adam. Give rare changed winners more
    # influence. The score is a weighted preference, not a calibrated win rate.
    rng = np.random.default_rng(64067)
    w = rng.normal(0.0, 0.18, (32, WIDTH))
    bias = np.full(32, 0.05)
    out = rng.normal(0.0, 0.015, 32)
    theta = [w, bias, out]
    m = [np.zeros_like(t) for t in theta]
    v = [np.zeros_like(t) for t in theta]
    weights = np.where(y == 0, 1.0, 3.0)
    for step in range(1, 61):
        h = np.maximum(0.0, x @ w.T + bias)
        d = (h @ out - y) * weights / weights.sum()
        grad = (d[:, None] * out) * (h > 0)
        for k, g in enumerate([grad.T @ x, grad.sum(0), h.T @ d]):
            g += 0.002 * theta[k]
            m[k] = 0.9 * m[k] + 0.1 * g
            v[k] = 0.999 * v[k] + 0.001 * g * g
            theta[k] -= (
                0.008
                * (m[k] / (1 - 0.9**step))
                / (np.sqrt(v[k] / (1 - 0.999**step)) + 1.0e-8)
            )
    return tuple(np.round(q, 7) for q in theta)


def predict(x, params):
    w, b, o = params
    return np.maximum(0.0, x @ w.T + b) @ o


def train(pool, model, log, binary_sha, blocks=2, limit=4):
    groups, x, y, counts = read(pool, model, log, binary_sha, blocks, limit)
    if set(groups) != set(range(8)) or len(x) < 32 or not np.any(y):
        raise ValueError("insufficient training data")
    cv = np.empty(len(x))
    for k in range(4):
        test = groups % 4 == k
        cv[test] = predict(x[test], fit(x[~test], y[~test]))
    params = fit(x, y)
    sample = x[np.linspace(0, len(x) - 1, 8, dtype=int)]
    head = dict(
        schema=SCHEMA,
        margin=MARGIN,
        input=params[0].tolist(),
        bias=params[1].tolist(),
        output=params[2].tolist(),
        checks=[
            [row.tolist(), float(np.round(value, 7))]
            for row, value in zip(sample, predict(sample, params))
        ],
    )
    checkpoint = json.loads(model.read_bytes())
    if (
        checkpoint.get("burn") != "curve-v1"
        or checkpoint.get("outcome_version") != 66
        or "burn_head" in checkpoint
    ):
        raise ValueError("expected v66")

    def metrics(pred):
        choose = pred > MARGIN
        return dict(
            choices=int(choose.sum()),
            gained=int(((y == 1) & choose).sum()),
            lost=int(((y == -1) & choose).sum()),
        )

    stats = dict(
        counts=counts, train=metrics(predict(x, params)), held_out_pilots=metrics(cv)
    )
    return dict(checkpoint, burn_head=head, outcome_version=67), stats


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["binary", "pool", "model", "log", "out"]:
        p.add_argument(k, type=Path)
    args = p.parse_args()
    ck, stats = train(args.pool, args.model, args.log, digest(args.binary))
    args.out.write_text(json.dumps(ck, separators=(",", ":")))
    print(json.dumps(stats, indent=2, sort_keys=True))
