"""Evaluate both frozen hand fits and a same-checkpoint collapse on the reused training check."""

import sys, json
from pathlib import Path
import numpy as np
import torch
from jepa_features import digest
from jepa_frontier import load, check
from jepa_hand_fit import Data, BATCH, interval
from jepa_hand_mixture import likelihood
from jepa_hand_mixture_fit import ARMS, batch, frozen, register
from jepa_worlds import manifest


def summary(scores, take):
    return dict(
        n=int(take.sum()), **{k: float(v[take].mean()) for k, v in scores.items()}
    )


@torch.inference_mode()
def evaluate(a):
    torch.set_num_threads(1)
    out, report = register(a)
    path = out / "freeze/settings.json"
    lock = load(path)
    check(
        lock["settings"] == digest(out / "settings.json")
        and all(lock["models"][arm] == digest(out / (arm + ".pt")) for arm in ARMS),
        "lost fit",
    )
    manifest(out / "check", dict(program=digest(__file__), lock=digest(path)))
    d = Data(a, report)
    ids = d.ids[2]
    meta = d.meta[ids]
    jobs = load(a / "boundaries/settings.json")["jobs"]
    fit, held = [
        {x for job in jobs if job["fold"] == fold for x in job["pair"]}
        for fold in (0, 2)
    ]
    check(len(fit) == 48 and len(held) == 24 and not fit & held, "split")
    groups = np.array([str(sorted(jobs[i]["pair"])) for i in meta[:, 0]])
    fmts = np.array([jobs[i]["format"] for i in meta[:, 0]])
    check(
        len(set(groups)) == 36
        and len(set(fmts)) == 6
        and all(jobs[i]["fold"] == 2 for i in meta[:, 0]),
        "groups",
    )
    evidence = dict(ids=ids, meta=meta, groups=groups, formats=fmts)
    prior = np.load(a / "hand-study/scores.npz")
    check(
        all(np.array_equal(v, prior[k]) for k, v in evidence.items()),
        "changed check rows",
    )
    scores = {"history": prior["history"]}
    errors = {}
    models = {arm: frozen(a, out, arm)[0] for arm in ARMS}
    for arm in (*ARMS, "collapsed"):
        source, mode = ("mixture", "pooled") if arm == "collapsed" else (arm, arm)
        weights, probs, exact, approx = [], [], [], []
        for i in range(0, len(ids), BATCH):
            take = ids[i : i + BATCH]
            args = batch(models[source], d, take, mode)
            weights.append(args[0].numpy())
            probs.append(args[1].exp().numpy())
            approx.append(likelihood(*args).numpy())
            exact.append(likelihood(*args, reference=True).numpy())
        w, p = np.concatenate(weights), np.concatenate(probs)
        check(
            w.shape[0] == meta[:, 6].sum() and (w >= 0.05).all() and (w <= 20).all(),
            "unusable sample weights",
        )
        check(
            (p > 0).all() and np.allclose(p.sum(1), 1.0, rtol=0, atol=2e-7),
            "invalid mixture",
        )
        evidence[arm + "_rates"] = w
        evidence[arm + "_prob"] = p
        ll = np.concatenate(exact)
        errors[arm] = float(abs(ll - np.concatenate(approx)).max())
        scores[arm] = ll + d.mult[ids]
        check(
            np.isfinite(scores[arm]).all() and scores[arm].max() < 1e-5,
            "invalid log score",
        )
    length = (d.take[ids] > 0).sum(1)
    one = length == 1
    same = float(abs(scores["mixture"][one] - scores["collapsed"][one]).max())
    check(same < 1e-5, "single-slot control")
    result = dict(
        plan=digest(out / "check/settings.json"),
        inputs=lock["models"],
        scores=summary(scores, length > 0),
        primary=interval(scores["mixture"] - scores["pooled"], groups),
        vs_history={k: interval(scores[k] - scores["history"], groups) for k in ARMS},
        same_weights=interval(scores["mixture"] - scores["collapsed"], groups),
        by_format={str(f): summary(scores, fmts == f) for f in sorted(set(fmts))},
        by_size={str(j): summary(scores, length == j) for j in np.unique(length)},
        quadrature_errors=errors,
        single_slot_error=same,
        scope="Reused six-format hand check only. Disjoint from fit decks. No game outcomes.",
    )
    np.savez_compressed(out / "scores.npz", **evidence, **scores)
    result["evidence"] = digest(out / "scores.npz")
    (out / "result.json").write_text(
        json.dumps(result, indent=2, allow_nan=False) + "\n"
    )
    print(result["scores"], result["primary"], result["same_weights"], flush=True)


if __name__ == "__main__":
    evaluate(Path(sys.argv[1]))
