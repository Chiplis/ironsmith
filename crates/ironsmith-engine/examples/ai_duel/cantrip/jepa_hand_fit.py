"""Compare full-hand likelihoods on disjoint lists from the teacher collection."""

import argparse, json, time
from pathlib import Path
import numpy as np
import torch
from torch.nn import functional as F
from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_data import MAX
from jepa_hand_sampler import (
    Rates,
    align,
    weight,
    log_specific,
    exact,
    multiplicity,
    STEPS,
    ORDER,
)
from jepa_posterior import network
from jepa_race import assets
from jepa_worlds import manifest

HERE = Path(__file__).resolve().parent
ARMS = ("legacy", "snapshot", "history")
EPOCHS = 8
SEED = 260411
BATCH = 384


def setup(a):
    data = a / "hand-data"
    cfg = load(data / "settings.json")
    report = load(data / "result.json")
    check(
        digest(data / "settings.json") == report["settings"]
        and digest(data / "data.npz") == report["data"]
        and cfg["assets"] == assets()
        and cfg["boundaries"] == digest(a / "boundaries/settings.json")
        and cfg["limit"] == MAX
        and all(digest(HERE / f) == s for f, s in cfg["files"].items()),
        "hand inputs changed",
    )
    out = a / "hand-study"
    manifest(
        out,
        dict(
            source=digest(data / "result.json"),
            code={
                f: digest(HERE / f)
                for f in (
                    "jepa_hand_sampler.py",
                    "jepa_hand_fit.py",
                    "test_jepa_hand.py",
                )
            },
            original=digest(a / "hand.pt"),
            assets=assets(),
            seed=SEED,
            epochs=EPOCHS,
            batch=BATCH,
            steps=STEPS,
            order=ORDER,
            arms=list(ARMS),
            primary="Mean log probability of the actual unordered hidden hand in nats, history minus same network on a single view. Fit fold 0, check fold 2, drop mixed pairs. Both seats. Paired percentile bootstrap resampling unordered matchups. All 6 formats.",
            controls="Retrain the old binary head on the same fitting positions. Also show uniform and previously fitted hand.pt, which may have seen the check lists.",
            sampling="Sequential per-copy probability proportional to remaining rates without replacement. Exact subset recurrence for evaluation. One to nine hidden slots.",
        ),
    )
    return out, report


class Data:
    def __init__(self, a, report):
        z = np.load(a / "hand-data/data.npz")
        self.meta = z["meta"]
        self.names = z["names"]
        self.x = torch.from_numpy(np.pad(z["x"].astype("f"), ((1, 0), (0, 0))))
        self.links = torch.from_numpy(align(self.meta, self.names))
        self.width = report["width"]
        self.copies = torch.from_numpy(z["copies"].astype("f"))
        self.hidden = torch.from_numpy(z["hidden"].astype("f"))
        n = len(self.meta)
        self.take = np.zeros((n, MAX), dtype=np.int64)
        self.mult = np.zeros(n)
        self.ids = {}
        for fold in (0, 2):
            self.ids[fold] = np.flatnonzero(
                (self.meta[:, 1] == fold) & (self.meta[:, -1] > 0)
            )
            check(
                len(self.ids[fold]) == report["status"][str(fold)]["scored"], "coverage"
            )
        h = self.hidden.numpy().astype(int)
        m = self.copies.numpy().astype(int)
        for i in np.r_[self.ids[0], self.ids[2]]:
            first, k = self.meta[i, 5:7]
            idx = np.arange(first, first + k)
            actual = np.repeat(np.arange(k), h[idx])
            check(
                1 <= len(actual) <= MAX
                and (m[idx] >= h[idx]).all()
                and m[idx].sum() > len(actual),
                "invalid hand",
            )
            self.take[i, : len(actual)] = actual + 1
            self.mult[i] = multiplicity(m[idx], h[idx])

    def batch(self, ids):
        first, k = self.meta[ids, 5:7].T
        offset = k.cumsum() - k
        group = np.repeat(np.arange(len(ids)), k)
        idx = torch.from_numpy(np.arange(k.sum()) + (first - offset)[group])
        take = self.take[ids]
        slots = torch.from_numpy(np.where(take == 0, 0, take + offset[:, None]))
        return idx, torch.from_numpy(group), slots

    def scores(self, net, method, ids):
        idx, group, slots = self.batch(ids)
        n = len(ids)
        m = self.copies[idx]
        h = self.hidden[idx]
        legacy = method in ("legacy", "original")
        if method == "uniform":
            w = torch.ones_like(h)
        elif legacy:
            pred = net(self.x[idx + 1, : self.width]).flatten()
            w = weight(pred, group, n, True)
        else:
            link = self.links[idx + 1]
            pred = net(self.x, link if method == "history" else link[:, -1:])
            w = weight(pred, group, n)
        selected = F.pad(w, (1, 0))[slots]
        remaining = torch.zeros(n).index_add_(0, group, w * (m - h))
        if method == "legacy" and net.training:
            total = torch.zeros(n).index_add_(0, group, m)
            frac = ((slots > 0).sum(1) / total).clamp(0.001, 0.95)
            base = -torch.log1p(-frac[group]) * m
            p = (-torch.expm1(-base * pred.clamp(-3, 3).exp())).clamp(1e-6, 1 - 1e-6)
            return F.binary_cross_entropy(p, (h > 0).float())
        if net is not None and net.training:
            return -log_specific(selected, remaining).mean()
        return w, selected, remaining


def train(d, method, out):
    torch.manual_seed(SEED)
    rng = np.random.default_rng(SEED)
    net = network(d.width) if method == "legacy" else Rates(d.x.shape[1])
    opt = torch.optim.AdamW(net.parameters(), lr=0.003, weight_decay=0.015)
    history = []
    for epoch in range(EPOCHS):
        example = rng.permutation(d.ids[0])
        total = 0.0
        for start in range(0, len(example), BATCH):
            ids = example[start : start + BATCH]
            loss = d.scores(net, method, ids)
            opt.zero_grad()
            loss.backward()
            torch.nn.utils.clip_grad_norm_(net.parameters(), 2.0)
            opt.step()
            total += float(loss.detach()) * len(ids)
        history.append(total / len(example))
        check(np.isfinite(history[-1]), "nonfinite")
        print(
            method,
            epoch + 1,
            round(history[-1], 5),
            round(time.process_time(), 3),
            flush=True,
        )
    torch.save(
        dict(
            schema=1,
            width=d.width if method == "legacy" else int(d.x.shape[1]),
            model=method,
            steps=STEPS,
            assets=assets(),
            parameters=net.state_dict(),
            loss=history,
            plan=digest(out / "settings.json"),
        ),
        out / f"{method}.pt",
    )


def restore(path, kind, sig):
    saved = torch.load(path, map_location="cpu", weights_only=True)
    check(saved["schema"] == 1 and saved["assets"] == assets(), "hand model assets")
    if kind == "original":
        net = network(saved["width"])
        net.load_state_dict(saved["weights"])
    else:
        check(
            saved["model"] == kind and saved["steps"] == STEPS and saved["plan"] == sig,
            "wrong fit",
        )
        net = network(saved["width"]) if kind == "legacy" else Rates(saved["width"])
        net.load_state_dict(saved["parameters"])
    return net.eval().requires_grad_(False)


def interval(delta, groups):
    _, g = np.unique(groups, return_inverse=True)
    n = np.bincount(g)
    gain = np.bincount(g, weights=delta)
    draws = np.random.default_rng(SEED + 1).integers(len(n), size=(12000, len(n)))
    boot = gain[draws].sum(1) / n[draws].sum(1)
    return dict(
        mean=float(np.mean(delta)),
        interval95=np.quantile(boot, [0.025, 0.975]).tolist(),
        groups=len(n),
    )


@torch.inference_mode()
def evaluate(a, out, d):
    cfg = load(a / "boundaries/settings.json")["jobs"]
    keys = {
        fold: {deck for j in cfg if j["fold"] == fold for deck in j["pair"]}
        for fold in (0, 2)
    }
    check(not keys[0] & keys[2], "lists crossed folds")
    ids = d.ids[2]
    groups = np.array([str(sorted(cfg[i]["pair"])) for i in d.meta[ids, 0]])
    fmts = np.array([cfg[i]["format"] for i in d.meta[ids, 0]])
    check(len(set(groups)) == 36 and len(set(fmts)) == 6, "wrong groups")
    sig = digest(out / "settings.json")
    paths = {arm: out / f"{arm}.pt" for arm in ARMS}
    paths["original"] = a / "hand.pt"
    check(
        digest(paths["original"]) == load(out / "settings.json")["original"],
        "stale prior",
    )
    files = {name: digest(p) for name, p in paths.items()}
    # No access to check scores until each model is final.
    report = dict(
        settings=sig,
        models=files,
        fit=len(d.ids[0]),
        check=len(ids),
        groups=len(set(groups)),
        scores={},
        differences={},
        by_format={},
    )
    evidence = dict(ids=ids, meta=d.meta[ids], groups=groups, formats=fmts)
    for arm in ("uniform", "original", *ARMS):
        net = None if arm == "uniform" else restore(paths[arm], arm, sig)
        batches = [
            d.scores(net, arm, ids[start : start + BATCH])
            for start in range(0, len(ids), BATCH)
        ]
        weights, selected, remaining = [torch.cat(parts) for parts in zip(*batches)]
        probability = exact(selected.numpy(), remaining.numpy())
        ll = np.log(probability) + d.mult[ids]
        err = float(
            abs(log_specific(selected, remaining).numpy() - np.log(probability)).max()
        )
        check(np.isfinite(ll).all() and (ll <= 1e-6).all(), "invalid probabilities")
        evidence[arm] = ll
        evidence[arm + "_weights"] = weights.numpy()
        report["scores"][arm] = dict(mean=float(ll.mean()), quadrature_max_abs=err)
        print(arm, report["scores"][arm], flush=True)
    for alt in ("uniform", "legacy", "original", "snapshot"):
        report["differences"][alt] = interval(
            evidence["history"] - evidence[alt], groups
        )
    report["snapshot_vs_legacy"] = interval(
        evidence["snapshot"] - evidence["legacy"], groups
    )
    for fmt in sorted(set(fmts)):
        take = fmts == fmt
        report["by_format"][fmt] = dict(
            n=int(take.sum()),
            **{name: float(evidence[name][take].mean()) for name in report["scores"]},
        )
    np.savez_compressed(out / "scores.npz", **evidence)
    report["evidence"] = digest(out / "scores.npz")
    report["process_seconds"] = time.process_time()
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report["differences"], flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--register-only", action="store_true")
    arg = parser.parse_args()
    a = arg.root
    torch.set_num_threads(1)
    out, report = setup(a)
    if arg.register_only:
        return
    d = Data(a, report)
    print(
        "shapes",
        d.x.shape,
        len(d.ids[0]),
        len(d.ids[2]),
        time.process_time(),
        flush=True,
    )
    for method in ARMS:
        path = out / f"{method}.pt"
        if path.exists():
            restore(path, method, digest(out / "settings.json"))
        else:
            train(d, method, out)
    evaluate(a, out, d)


if __name__ == "__main__":
    main()
