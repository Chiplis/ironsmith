"""Independently refit conditional first-seven ranks and reconstruct held scores."""

from pathlib import Path
from collections import defaultdict, Counter
from itertools import combinations
import sys, json, time
import numpy as np
from jepa_frontier import check, load, digest


def contrasts(z, prefix):
    groups = defaultdict(list)
    ids = z[prefix + "order"]
    y = z[prefix + "winner"]
    for i, pair in enumerate(ids):
        groups[tuple(pair)].append(i)
    first = []
    second = []
    for key, games in groups.items():
        check(
            len(games) <= 6 and len(set(z[prefix + "group"][games])) == 1, "mixed group"
        )
        for i, j in combinations(games, 2):
            if y[i] == y[j]:
                continue
            if y[i] == 0:
                i, j = j, i
            first.append(i)
            second.append(j)
    return np.array(first), np.array(second)


def refit(x, penalty):
    w = np.zeros(x.shape[1])
    for _ in range(48):
        q = 1 / (1 + np.exp((x @ w).clip(-60, 60)))
        grad = x.T @ q - penalty * w
        if abs(grad).max() < 1e-7:
            return w
        h = x.T @ ((q * (1 - q))[:, None] * x) + np.eye(len(w)) * penalty
        w += np.linalg.solve(h, grad)
    raise ValueError("unconverged independent solution")


def audit(a):
    src = a / "london-study"
    cfg = load(src / "settings.json")
    sig = load(src / "result.json")
    for k, f in [
        ("plan", "settings.json"),
        ("heads", "heads/settings.json"),
        ("choices", "choices/settings.json"),
        ("games", "games.npz"),
    ]:
        check(digest(src / f) == sig[k], "model integrity")
    heads = load(src / "heads/settings.json")["heads"]
    with np.load(src / "games.npz", allow_pickle=False) as archive:
        d = dict(archive)
    jobs = load(a / "sevens/settings.json")["jobs"]
    assigned = {}
    for i, j in enumerate(jobs):
        for seed in j["seeds"]:
            check(seed not in assigned, "duplicate training deal")
            assigned[seed] = (
                i // 2,
                j["fold"],
                j["pair"][::-1] if seed & 1 else j["pair"],
            )
    check(
        len(assigned) == 3648 and len(d["fit_seed"]) + len(d["check_seed"]) == 3347,
        "wrong coverage",
    )
    known = set(d["fit_order"].ravel())
    unseen = set(d["check_order"].ravel()) - known
    check((len(known), len(unseen)) == (48, 24), "wrong held lists")
    for part in ("fit_", "check_"):
        for seed, g, f, order in zip(
            *[d[part + k] for k in ("seed", "group", "fold", "order")], strict=True
        ):
            check(
                assigned.pop(seed) == (g, f, order.tolist())
                and f == sum(k in unseen for k in order)
                and (f == 0) == (part == "fit_"),
                "invalid membership",
            )
    aa, bb = contrasts(d, "fit_")
    i, j = contrasts(d, "check_")
    check(
        len(aa) == sig["fit_pairs"] and len(i) == sig["test_pairs"], "wrong pair counts"
    )
    err = 0.0
    loss = {}
    for k, h in heads.items():
        fit = d["fit_" + k]
        x = fit[aa, 0] - fit[aa, 1] - fit[bb, 0] + fit[bb, 1]
        penalty = cfg["penalties"][np.argmin(h["cv"])]
        check(penalty == h["penalty"], "changed penalty")
        w = refit(x, penalty)
        error = float(np.abs(w - h["weights"]).max())
        err = max(err, error)
        check(error < 5e-5, "different optimizer solution")
        scores = d["check_" + k] @ h["weights"]
        visible = np.stack(
            [scores[i, 0] - scores[j, 0], scores[j, 1] - scores[i, 1]], axis=1
        )
        loss[k] = np.log1p(np.exp(-visible)).mean(1)
        np.testing.assert_allclose(
            loss[k].mean(), sig["methods"][k]["log_loss"], atol=1e-11
        )
    effect = loss["match"] - loss["keep"]
    group = d["check_group"][i]
    held = sorted({k // 2 for k, r in enumerate(jobs) if r["fold"]})
    counts = np.array([sum(group == g) for g in held])
    sums = np.array([sum(effect[group == g]) for g in held])
    rng = np.random.default_rng(cfg["bootstrap"])
    take = rng.choice(180, size=(12000, 180))
    interval = np.percentile(sums[take].sum(1) / counts[take].sum(1), [2.5, 97.5])
    np.testing.assert_allclose(interval, sig["primary"]["interval95"], atol=1e-10)
    np.testing.assert_allclose(effect.mean(), sig["primary"]["delta"], atol=1e-10)
    fmts = np.array([jobs[2 * g]["format"] for g in group])
    formats = {
        k: dict(
            pairs=int(np.count_nonzero(fmts == k)),
            delta=float(effect[fmts == k].mean()),
        )
        for k in sorted(set(fmts.tolist()))
    }
    choices = load(src / "choices/settings.json")["rows"]
    dev = load(a / "dev/settings.json")["games"]
    totals = {k: Counter() for k in heads}
    check(len(choices) == 96, "wrong development coverage")
    for n, r in enumerate(choices):
        deal, s = divmod(n, 2)
        h = load(a / f"redraw-effects/{deal:03}-{s}.json.gz")
        check(
            r["deal"] == deal
            and r["seat"] == s
            and h["game"] == dev[deal]
            and h["info"]["actor"] == s
            and r["redraw"] == h["info"]["redraw"],
            "invalid opening pair",
        )
        for k, v in r["decisions"].items():
            check(
                v["redraw"] == (h["info"]["redraw"] or v["advantage"] < cfg["cutoff"]),
                "inconsistent policy",
            )
            changed = h["info"]["redraw"] != v["redraw"]
            end = h["other"] if changed else h["teacher"]
            win = end.get("winner") == s and "error" not in end
            old = h["teacher"].get("winner") == s and "error" not in h["teacher"]
            totals[k].update(
                changes=changed,
                wins=win,
                errors="error" in end,
                rescues=win and not old,
                lost=old and not win,
            )
    for k, t in totals.items():
        check(
            all(sig["development"]["arms"][k][name] == v for name, v in t.items()),
            "bad development count",
        )
    report = dict(
        program=digest(Path(__file__)),
        source=digest(src / "result.json"),
        fit_pairs=len(aa),
        check_pairs=len(i),
        held_decks=len(unseen),
        max_weight_error=err,
        interval95=interval.tolist(),
        delta=float(effect.mean()),
        by_format=formats,
        development=totals,
    )
    path = src / "audit.tmp"
    path.write_text(json.dumps(report, indent=2) + "\n")
    path.replace(src / "audit.json")
    print(report, flush=True)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    if "--follow" in sys.argv:
        while not (a / "london-study/result.json").is_file():
            time.sleep(15)
    audit(a)
