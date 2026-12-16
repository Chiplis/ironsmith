"""Paired first-hand ranking and a separate counterfactual test on development deals."""

from pathlib import Path
import sys, time, json
import numpy as np
from jepa_features import digest
from jepa_frontier import load, check
from jepa_worlds import manifest
from jepa_london_data import labels, assemble
from jepa_london import train, Opening, ARMS, CUTOFF, PENALTIES

HERE = Path(__file__).resolve().parent
SOURCE = (
    "jepa_london.py",
    "jepa_london_data.py",
    "jepa_london_study.py",
    "test_jepa_london.py",
    "jepa_curve.py",
    "jepa_sevens.py",
    "jepa_boundaries.py",
)
SEED = 87034


def register(a):
    out = a / "london-study"
    cfg = load(a / "sevens/settings.json")
    check(
        cfg["actor"] == digest(a / "actor-opening-training")
        and cfg["files"]["train.json"] == digest("train.json")
        and cfg["files"]["v115.json"] == digest("v115.json"),
        "changed training policy",
    )
    outcomes, files = labels(a)
    dev = load(a / "dev/settings.json")
    old = load(a / "redraw-effects/settings.json")
    check(
        old["source"]["schedule"] == digest(a / "dev/settings.json")
        and old["source"]["actor"] == digest(a / "actor-open")
        and len(dev["games"]) == 48
        and dev["checksums"]["v115.json"] == digest("v115.json"),
        "different teacher",
    )
    inputs = [
        "sevens/settings.json",
        "redraw-effects/settings.json",
        "redraw-effects/result.json",
        "dev/settings.json",
    ]
    for i, g in enumerate(dev["games"]):
        check(g["file"] == "train.json" and g["seed"] not in outcomes, "overlap")
        inputs.append(f"dev/{i:03}.json.gz")
        for s in (0, 1):
            inputs.append(f"redraw-effects/{i:03}-{s}.json.gz")
    manifest(
        out,
        dict(
            source={k: digest(HERE / k) for k in SOURCE},
            inputs={k: digest(a / k) for k in inputs},
            outcomes=files,
            arms=list(ARMS),
            penalties=list(PENALTIES),
            bootstrap=SEED,
            cutoff=CUTOFF,
            design="Fit on repeated training games sharing two decks, seat assignment and opponent policy. Pair every two shuffles with different winners. The regression estimates relative value of keeping the first seven versus v115 redrawing. It has no intercept and ignores the identity of discarded hands. It can request more redraws but cannot undo v115 redraws.",
            split="Use 124 training matchups for fitting and five grouped regularization folds. Check 180 other training matchups with one or both lists unseen. Exclude draws and failures from conditional ranking. Both public lists may be used. All modeling choices frozen before assembling hand features with labels.",
            primary="On each pair of shuffles with different winners, compare the log loss of the matchup model to the keep indicator alone. At prediction score each seat from its own hand and the two decklists. Average the losses of both perspectives. Negative favors the matchup model. Bootstrap 12000 times over all 180 unordered matchups.",
            secondary="Measure when both sevens were kept by the player, and when both lists were absent from fit. Also measure using both players as if separately observed for training. Apply frozen policies to the existing 96 paired alternative opening records from development. Count nonwins for errors, always preserve the later v115 policy and bootstrap by deal. These previously inspected games do not establish strength.",
        ),
    )
    return out, outcomes


def compare(delta, groups, all_groups):
    keys = np.asarray(sorted(all_groups))
    indices = np.searchsorted(keys, groups)
    check(
        delta.shape == groups.shape
        and len(delta) > 0
        and (keys[indices] == groups).all(),
        "invalid matchup groups",
    )
    sums = np.bincount(indices, weights=delta, minlength=len(keys))
    n = np.bincount(indices, minlength=len(keys))
    draws = np.random.default_rng(SEED).integers(len(keys), size=(12000, len(keys)))
    den = n[draws].sum(1)
    check((den > 0).all(), "empty comparison")
    return dict(
        n=len(delta),
        groups=len(keys),
        contributing=int((n > 0).sum()),
        delta=float(delta.mean()),
        interval95=np.percentile(sums[draws].sum(1) / den, [2.5, 97.5]).tolist(),
    )


def evaluate(d, games, folds, heads):
    lookup = {s: i for i, s in enumerate(games["seed"])}
    indices = np.array([[lookup[s] for s in row] for row in d["seeds"]])
    x, y = indices.T
    check(
        (games["order"][x] == games["order"][y]).all()
        and (games["winner"][x] - games["winner"][y] == d["y"]).all(),
        "bad ordered comparison",
    )
    both = (games["keep"][x, :, 0] == 1) & (games["keep"][y, :, 0] == 1)
    independent = d["fold"] == 2
    out, raw = {}, {}
    for k in ARMS:
        w = np.array(heads[k]["weights"])
        p = games[k] @ w
        score = (p[x] - p[y]) * np.array([1.0, -1.0])
        np.testing.assert_allclose(score.sum(1), d[k] @ w, atol=1.0e-8)
        signed = d["y"][:, None] * score
        per = np.logaddexp(0, -signed)
        raw[k] = per
        mask = games["keep"][:, :, 0] > 0
        out[k] = dict(
            log_loss=float(per.mean()),
            paired_oracle_loss=float(np.logaddexp(0, -signed.sum(1)).mean()),
            both_kept_loss=float(per[both].mean()),
            novel_loss=float(per[independent].mean()),
            extra_redraws=int(((p < CUTOFF) & mask).sum()),
            teacher_keeps=int(mask.sum()),
            accuracy=float(((signed > 0) + 0.5 * (signed == 0)).mean()),
        )
    for k in ARMS:
        effect = raw[k] - raw["keep"]
        out[k]["vs_keep"] = compare(effect.mean(1), d["group"], folds)
        out[k]["both_kept"] = compare(
            effect[both], np.repeat(d["group"][:, None], 2, axis=1)[both], folds
        )
        out[k]["both_new"] = compare(
            effect[independent].mean(1),
            d["group"][independent],
            [g for g, f in folds.items() if f == 2],
        )
    return out


def development(a, heads):
    src = load(Path("train.json"))
    engine = Opening(src["cards"])
    outcomes = []
    decklist = src["decks"]
    for i, deal in enumerate(load(a / "dev/settings.json")["games"]):
        ref = load(a / f"dev/{i:03}.json.gz")
        check(ref["game"] == deal, "dev schedule changed")
        for s in (0, 1):
            r = load(a / f"redraw-effects/{i:03}-{s}.json.gz")
            check(
                r["teacher"] == ref["end"]
                and r["seat"] == r["info"]["actor"] == s
                and r["game"] == deal,
                "incorrect intervention",
            )
            own = deal["pair"][s ^ (deal["seed"] & 1)]
            foe = deal["pair"][1 - (s ^ (deal["seed"] & 1))]
            decisions = {
                k: engine.decide(
                    r["info"], decklist[own]["main"], decklist[foe]["main"], heads[k]
                )
                for k in ARMS
            }

            def won(g):
                return int("error" not in g and g.get("winner") == s)

            # Join the archived outcomes only after all choices for this seat are final.
            outcomes.append(
                dict(
                    deal=i,
                    seat=s,
                    decisions=decisions,
                    redraw=r["info"]["redraw"],
                    base=won(r["teacher"]),
                    other=won(r["other"]),
                    base_error="error" in r["teacher"],
                    other_error="error" in r["other"],
                )
            )
    y = np.array([r["base"] for r in outcomes])
    alt = np.array([r["other"] for r in outcomes])
    base_error = np.array([r["base_error"] for r in outcomes])
    other_error = np.array([r["other_error"] for r in outcomes])
    report = {}
    for k in ARMS:
        select = np.array(
            [r["decisions"][k]["redraw"] != r["redraw"] for r in outcomes]
        )
        check(
            not any(r["redraw"] for i, r in enumerate(outcomes) if select[i]),
            "cannot undo a redraw",
        )
        pred = np.where(select, alt, y)
        report[k] = dict(
            changes=int(select.sum()),
            rescues=int((pred > y).sum()),
            lost=int((pred < y).sum()),
            wins=int(pred.sum()),
            errors=int(np.where(select, other_error, base_error).sum()),
            compared_to_teacher=compare(pred - y, np.arange(len(y)) // 2, range(48)),
        )
    return dict(games=len(y), teacher=int(y.sum()), arms=report), outcomes


def run(a, out, targets):
    plan = digest(out / "settings.json")
    ref = digest(a / "sevens/result.json")
    train_pairs, fit, seen = assemble(a, targets, True)
    heads = {
        k: train(train_pairs[k], train_pairs["y"], train_pairs["group"], k)
        for k in ARMS
    }
    manifest(out / "heads", dict(plan=plan, sevens=ref, heads=heads))
    pairs, test, unseen = assemble(a, targets, False)
    known = set(fit["order"].ravel())
    check(
        not set(seen) & set(unseen)
        and not set(fit["seed"]) & set(test["seed"])
        and all(
            sum(k not in known for k in pair) == fold
            for pair, fold in zip(test["order"], test["fold"], strict=True)
        ),
        "leakage between fit and checks",
    )
    check(
        len(test["winner"]) + len(fit["winner"])
        == sum(t is not None for t in targets.values()),
        "missing decisive games",
    )
    results = evaluate(pairs, test, unseen, heads)
    panel, choices = development(a, heads)
    manifest(out / "choices", dict(plan=plan, rows=choices))
    np.savez_compressed(
        out / "games.npz",
        **{"fit_" + k: v for k, v in fit.items()},
        **{"check_" + k: v for k, v in test.items()},
    )
    summary = dict(
        plan=plan,
        sevens=ref,
        heads=digest(out / "heads/settings.json"),
        choices=digest(out / "choices/settings.json"),
        games=digest(out / "games.npz"),
        fit=len(fit["winner"]),
        fit_pairs=len(train_pairs["y"]),
        test=len(test["winner"]),
        test_pairs=len(pairs["y"]),
        lists=len(known),
        primary=results["match"]["vs_keep"],
        methods=results,
        development=panel,
    )
    p = out / "result.tmp"
    p.write_text(json.dumps(summary, indent=2) + "\n")
    p.replace(out / "result.json")
    print(summary["primary"])
    print("development", panel)


if __name__ == "__main__":
    a = Path(sys.argv[1])
    only = "--register-only" in sys.argv
    check(only or (a / "london-study/settings.json").exists(), "register first")
    out, targets = register(a)
    print("Registered", digest(out / "settings.json"), flush=True)
    if not only:
        if "--follow" in sys.argv:
            while not (a / "sevens/result.json").is_file():
                time.sleep(15)
        run(a, out, targets)
