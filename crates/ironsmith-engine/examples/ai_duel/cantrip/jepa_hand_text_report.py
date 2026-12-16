"""Score frozen corrections, including a conditional check of previously unseen names."""

from pathlib import Path
import json, sys
import numpy as np
import torch

from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_fit import Data, interval
from jepa_hand_sampler import exact, log_specific
from jepa_hand_text import (
    ARMS,
    SEED,
    basis,
    frozen,
    prepare,
    register,
    gather,
    logrates,
)
from jepa_worlds import manifest


def problems(meta, names, hidden, copies, seen):
    """Hold out one unseen physical copy uniformly, never recomputing features."""
    unknown = ~np.isin(names, seen)
    rows, chosen, candidates, counts, groups, targets = [], [], [], [], [], []
    rng = np.random.default_rng(SEED + 1)
    pos = 0
    for i, k in enumerate(meta[:, 6]):
        ids = np.arange(pos, pos + k)
        pos += k
        in_hand = np.repeat(ids, hidden[ids])
        possible = in_hand[unknown[in_hand]]
        if not len(possible):
            continue
        y = int(rng.choice(possible))
        rest = hidden[ids].copy()
        rest[y - ids[0]] -= 1
        pool = copies[ids] - rest
        m = unknown[ids] & (pool > 0)
        if m.sum() < 2:
            continue
        fixed = np.repeat(ids, rest)
        targets.append(len(candidates) + int((ids[m] < y).sum()))
        chosen.append(np.pad(fixed + 1, (0, 8 - len(fixed))))
        groups.extend([len(rows)] * int(m.sum()))
        candidates.extend(ids[m])
        counts.extend(pool[m])
        rows.append(i)
    check(pos == len(names) and len(rows) > 0, "incomplete conditional check")
    return {
        k: np.array(v)
        for k, v in dict(
            rows=rows,
            rest=chosen,
            candidate=candidates,
            available=counts,
            task=groups,
            target=targets,
        ).items()
    }


def complete(rates, copies, group, q):
    """Probability of the withheld name given remaining names and unseen status.

    For a candidate with m copies and r already present, its combinatorial
    multiplicity changes by (m-r)/(r+1). The chance of hiding that name
    scales with (r+1), so each physical set has weight proportional to m-r.
    """
    base = np.bincount(group, weights=copies * rates)[q["rows"]]
    w = np.r_[0.0, rates][q["rest"]]
    ids = q["task"]
    choice = rates[q["candidate"]]
    taken = np.column_stack([choice, w[ids]])
    other = (base - w.sum(1))[ids] - choice
    mass = exact(taken, other) * q["available"]
    prob = mass / np.bincount(ids, weights=mass)[ids]
    check(
        np.isfinite(prob).all() and np.all(prob > 0) and np.all(prob <= 1),
        "invalid completion score",
    )
    return prob


def contrast(scores, group):
    return {
        f"text_vs_{k}": interval(scores["text"] - scores[k], group)
        for k in ("shuffled", "name", "history")
    }


@torch.inference_mode()
def evaluate(a):
    torch.set_num_threads(1)
    out, raw, table = register(a)
    lock = out / "freeze/settings.json"
    meta = load(lock)
    model = out / "models.pt"
    check(
        meta["models"] == digest(model)
        and meta["plan"] == digest(out / "settings.json"),
        "changed fit",
    )
    manifest(
        out / "check",
        dict(
            frozen=digest(lock),
            report=digest(__file__),
            tests=digest(Path(__file__).with_name("test_jepa_hand_text_report.py")),
        ),
    )
    ck = torch.load(model, map_location="cpu", weights_only=True)
    check(
        ck["plan"] == meta["plan"] and tuple(ck["weights"]) == ARMS,
        "unexpected weights",
    )
    d = Data(a, raw)
    ids = d.ids[2]
    old = np.load(a / "hand-study/scores.npz")
    check(
        np.array_equal(old["ids"], ids) and np.array_equal(old["meta"], d.meta[ids]),
        "other panel",
    )
    jobs = load(a / "boundaries/settings.json")["jobs"]
    split = [{x for g in jobs if g["fold"] == f for x in g["pair"]} for f in (0, 2)]
    check(
        len(split[0]) == 48 and len(split[1]) == 24 and not split[0] & split[1],
        "lists overlap",
    )
    groups = old["groups"]
    fmts = old["formats"]
    check(
        len(set(groups)) == 36 and len(set(fmts)) == 6 and len(ids) == 7318,
        "wrong schedule",
    )
    data = list(prepare(d, frozen(a), ids))
    idx, g, _ = d.batch(ids)
    idx, g = idx.numpy(), g.numpy()
    names = d.names[idx]
    copies = d.copies.numpy()[idx].astype(int)
    h = d.hidden.numpy()[idx].astype(int)
    seen = ck["seen"].numpy()
    actual_seen = np.unique(d.names[d.batch(d.ids[0])[0].numpy()])
    check(np.array_equal(seen, actual_seen), "fit vocabulary")
    novel = np.setdiff1d(np.unique(names), seen)
    check(
        len(novel) == 133 and not torch.count_nonzero(ck["weights"]["name"][novel]),
        "unseen names learned",
    )
    q = problems(d.meta[ids], names, h, copies, seen)
    ss, cs, err = {}, {}, {}
    evidence = dict(ids=ids, names=names, seen=seen, groups=groups, formats=fmts, **q)
    for arm in ("history", *ARMS):
        lookup = None
        if arm != "history":
            matrix = basis(table, arm)
            theta = ck["weights"][arm]
            lookup = theta if matrix is None else matrix @ theta
        rates = []
        logs = []
        checks = []
        for b in data:
            w = logrates(b, lookup)
            rates.append(w.numpy())
            selected, left = gather(b, w)
            logs.append(np.log(exact(selected.numpy(), left.numpy())))
            checks.append(log_specific(selected, left).numpy())
        rates = np.concatenate(rates)
        check(np.all((0.05 <= rates) & (rates <= 20)), "native range")
        ll = np.concatenate(logs)
        err[arm] = float(abs(ll - np.concatenate(checks)).max())
        ss[arm] = ll + d.mult[ids]
        probs = complete(rates, copies, g, q)
        cs[arm] = np.log(probs[q["target"]])
        evidence[arm + "_rates"] = rates
        evidence[arm + "_prob"] = probs
        evidence[arm + "_hidden"] = cs[arm]
        evidence[arm] = ss[arm]
        check(
            np.isfinite(ss[arm]).all() and max(ss[arm]) < 1e-5 and err[arm] < 1e-5,
            "inconsistent full-hand score",
        )
    check(abs(ss["history"] - old["history"]).max() < 1e-5, "history baseline")
    res = dict(
        settings=digest(out / "check/settings.json"),
        fit=meta["fit"],
        check=len(ids),
        unseen=len(novel),
        errors=err,
        scores={k: float(v.mean()) for k, v in ss.items()},
        differences=contrast(ss, groups),
        by_format={
            str(f): {k: float(v[fmts == f].mean()) for k, v in ss.items()}
            for f in sorted(set(fmts))
        },
        held_name=dict(
            cases=len(q["rows"]),
            names=len(np.unique(names[q["candidate"][q["target"]]])),
            scores={k: float(v.mean()) for k, v in cs.items()},
            differences=contrast(cs, groups[q["rows"]]),
        ),
        scope="Reused six-format teacher-only check. Both seats. No gameplay measured.",
    )
    np.savez_compressed(out / "scores.npz", **evidence)
    res["evidence"] = digest(out / "scores.npz")
    (out / "result.json").write_text(json.dumps(res, indent=2, allow_nan=False) + "\n")
    print(res["scores"], res["differences"], res["held_name"], flush=True)


if __name__ == "__main__":
    evaluate(Path(sys.argv[1]))
