"""Whole-game selection from matched search trajectories, one held format at a time."""

from pathlib import Path
import argparse, json

import numpy as np
from jepa_frontier import load, digest, check
from jepa_branch_rank import (
    BASE,
    EXPERTS,
    PENALTY,
    CUTOFF,
    RULES,
    streams,
    branches,
    lessons,
    choose,
    fit,
)

HERE = Path(__file__).resolve().parent
CODE = ("jepa_branch_rank.py", "jepa_branch_study.py", "test_jepa_branch_rank.py")
REPORTS = ("settings.json", "result.json", "audit.json")


def freeze(folder, entry):
    folder.mkdir(parents=True, exist_ok=True)
    p = folder / "settings.json"
    if p.exists():
        check(entry == load(p), "different experiment")
    else:
        tmp = p.with_suffix(".tmp")
        tmp.write_text(json.dumps(entry, indent=2, allow_nan=False) + "\n")
        tmp.replace(p)
    return digest(p)


def train_indices(games, mainboards, held):
    test = [i for i, g in enumerate(games) if g["format"] == held]
    decks = {mainboards[k] for i in test for k in games[i]["pair"]}
    train = [
        i
        for i, g in enumerate(games)
        if g["format"] != held and all(mainboards[k] not in decks for k in g["pair"])
    ]
    check(
        test
        and train
        and not {games[i]["seed"] for i in train} & {games[i]["seed"] for i in test},
        "overlapping deals",
    )
    return dict(train=train, test=test)


def register(a, out):
    schedule = a / "dev/settings.json"
    panel = load(schedule)
    games = panel["games"]
    hashes = panel["checksums"]
    for k in ("actor", "v115.json", "train.json", "names.json"):
        check(hashes[k] == digest(Path(k)), "wrong v115 environment")
    decks = load(Path("train.json"))["decks"]
    check(
        panel["split"] == "development"
        and len(games) == 48
        and len(EXPERTS) == 29
        and all(
            g["file"] == "train.json"
            and all(decks[k]["format"] == g["format"] for k in g["pair"])
            for g in games
        ),
        "wrong development panel",
    )
    mainboards = [tuple(sorted(d["main"].items())) for d in decks]
    folds = {
        f: train_indices(games, mainboards, f)
        for f in sorted({g["format"] for g in games})
    }
    check(
        len(folds) == 6 and all(len(f["test"]) == 8 for f in folds.values()),
        "unexpected folds",
    )
    actor = digest(a / "actor-segments")
    inputs = {
        k: digest(a / k)
        for k in (
            "dev/settings.json",
            "uniform-recheck/audit.json",
            "v84/jepa_frontier.py",
            "v92/jepa_match.py",
        )
    }
    check(
        load(a / "uniform-recheck/audit.json")["audit"]["native_replays"] == 95,
        "missing resource replays",
    )
    for k in EXPERTS:
        d = a / k
        meta = load(d / "settings.json")
        cfg = meta["cfg"]
        audit = load(d / "audit.json")
        result = load(d / "result.json")
        check(
            meta["schedule"] == inputs["dev/settings.json"]
            and cfg["actor_sha256"] == actor
            and cfg["segments"]
            and cfg["memo"]
            and cfg["condition"]
            and not cfg.get("gate")
            and audit["config"] == digest(d / "settings.json")
            and audit["games"] == result["games"] == 96
            and audit["outcomes"] == result["outcomes"],
            "different search or panel " + k,
        )
        for f in [
            *REPORTS,
            *(f"{i:03}-{s}.json.gz" for i in range(48) for s in (0, 1)),
        ]:
            inputs[k + "/" + f] = digest(d / f)
    spec = dict(
        source={k: digest(HERE / k) for k in CODE},
        inputs=inputs,
        actor=actor,
        experts=list(EXPERTS),
        folds=folds,
        penalty=PENALTY,
        cutoff=CUTOFF,
        rules=list(RULES),
        controller=BASE,
        primary="Guarded versus resources-segments on all 48 development deals, both seats. Change the first active recommendation only at predicted odds of at least 1.5 to one in favor of the rival. A nonwin scores zero including errors. Bootstrap both seats together, with a second interval resampling whole unordered matchups.",
        training="Fit a Bradley-Terry model separately for each excluded format. Exclude both seats and any repeated deck composition in the held format. Fit on every disagreement in the remaining formats. Weight pairs of alternatives equally at a fork and mix supporting players uniformly. Each result refers to a full continuation with that player.",
        scope="Previously explored development data. Only the selector is fit across formats here. Frozen players can have seen development lists or outcomes. The estimate is exploratory and cannot establish strength against v115. Hold validation and confirmation separate.",
        secondary="Unrestricted ranking, requiring two recommendations to change the leader, rank by expert membership and support alone, plurality, and best achievable coverage inside this finite set. The coverage bound uses outcomes and is never a policy.",
    )
    return games, spec, freeze(out, spec)


def load_game(a, g, i, s, inputs):
    winners = {}
    errors = []
    rows = {}
    records = {}
    end = {}
    for k in EXPERTS:
        key = f"{k}/{i:03}-{s}.json.gz"
        check(digest(a / key) == inputs[key], "altered trajectories")
        d = load(a / key)
        check(
            d["seat"] == s and d["seed"] == g["seed"] and d.get("matchup", g) == g,
            "different seat or deal",
        )
        e = d["end"]
        check(
            "error" in e or e.get("winner") in (0, 1, None) and "winner" in e,
            "absent outcome",
        )
        if "error" in e:
            errors.append(k)
        winners[k] = int("error" not in e and e.get("winner") == s)
        rows[k] = streams(d)
        moves = tuple((p["index"], p["choice"]) for p in d["changes"])
        terminal = (
            d["prompts"],
            e.get("winner"),
            e.get("turn"),
            e.get("life"),
            e.get("error"),
        )
        check(
            terminal == end.setdefault(moves, terminal),
            "identical game played to different results",
        )
        records[k] = (moves, terminal)
    tree = branches(rows)
    for group, q in tree.items():
        check(
            all(records[k][1][0] > q["index"] for k in group), "missing active player"
        )
    check(
        sum(len(q["ballot"]) - 1 for q in tree.values()) + 1 == len(end),
        "missing branch",
    )
    return tree, winners, errors, records


def report(rows, method):
    check(
        [(t["deal"], t["seat"]) for t in rows]
        == [(i, s) for i in range(48) for s in (0, 1)],
        "unpaired games",
    )
    score = np.array([r["scores"][method] for r in rows])
    base = np.array([r["scores"][BASE] for r in rows])
    delta = score - base

    def ci(keys, seed):
        named, idx = np.unique(keys, return_inverse=True)
        draws = np.random.default_rng(seed).integers(
            len(named), size=(12000, len(named))
        )
        wins = np.bincount(idx.reshape(-1), weights=delta)
        n = np.bincount(idx.reshape(-1))
        return np.quantile(
            wins[draws].sum(1) / n[draws].sum(1), [0.025, 0.975]
        ).tolist()

    return dict(
        wins=int(score.sum()),
        errors=sum(r["errors"][method] for r in rows),
        reference=int(base.sum()),
        gained=int((delta > 0).sum()),
        lost=int((delta < 0).sum()),
        rate=float(score.mean()),
        delta=float(delta.mean()),
        deal95=ci([r["deal"] for r in rows], 14301),
        matchup95=ci([r["matchup"] for r in rows], 14302),
        formats={
            f: int(sum(d for d, r in zip(delta, rows, strict=True) if r["format"] == f))
            for f in sorted({r["format"] for r in rows})
        },
    )


def run(a, out, games, spec, plan):
    data = {}
    for i, g in enumerate(games):
        for s in (0, 1):
            data[i, s] = load_game(a, g, i, s, spec["inputs"])
    predictions = {}
    fits = {}
    for f, fold in spec["folds"].items():
        samples = [
            p for i in fold["train"] for s in (0, 1) for p in lessons(*data[i, s][:2])
        ]
        heads = fit(samples)
        fits[f] = dict(
            weights={k: v.tolist() for k, v in heads.items()},
            samples=len(samples),
            weight=float(sum(p + n for _, p, n in samples)),
        )
        for i in fold["test"]:
            for s in (0, 1):
                tree = data[i, s][0]
                predictions[i, s] = {rule: choose(tree, heads, rule) for rule in RULES}
    frozen = freeze(out / "fits", dict(plan=plan, models=fits))
    chosen = freeze(
        out / "choices",
        dict(plan=plan, fits=frozen, events=[predictions[key] for key in sorted(data)]),
    )
    print("locked", chosen, flush=True)
    rows = []
    for (i, s), (tree, wins, errors, paths) in data.items():
        g = games[i]
        scores = {BASE: wins[BASE]}
        failed = {BASE: BASE in errors}
        changed = {}
        witnesses = {}
        for rule, answer in predictions[i, s].items():
            k = answer["witness"]
            check(
                all(paths[v] == paths[k] for v in answer["survivors"]),
                "ambiguous endpoint",
            )
            scores[rule] = wins[k]
            failed[rule] = k in errors
            changed[rule] = paths[k][0] != paths[BASE][0]
            witnesses[rule] = k
        rows.append(
            dict(
                deal=i,
                seat=s,
                format=g["format"],
                matchup=str(sorted(g["pair"])),
                scores=scores,
                errors=failed,
                changed=changed,
                witnesses=witnesses,
                visited=len(tree),
                paths=sum(len(q["ballot"]) - 1 for q in tree.values()) + 1,
                reachable=max(wins.values()),
            )
        )
    for k in EXPERTS:
        check(
            sum(d[1][k] for d in data.values())
            == load(a / k / "result.json")["outcomes"]["wins"],
            "wrong expert score",
        )
    stats = {
        rule: dict(**report(rows, rule), changed=sum(r["changed"][rule] for r in rows))
        for rule in RULES
    }
    freeze(
        out / "comparison",
        dict(
            plan=plan,
            choices=chosen,
            fits=frozen,
            rows=rows,
            methods=stats,
            branches=sum(r["visited"] for r in rows),
            paths=sum(r["paths"] for r in rows),
            reachable=sum(r["reachable"] for r in rows),
        ),
    )
    for k, v in stats.items():
        print(k, v, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("--register-only", action="store_true")
    args = p.parse_args()
    out = args.root / "branch-rank"
    check(args.register_only or (out / "settings.json").is_file(), "register first")
    games, spec, plan = register(args.root, out)
    if not args.register_only:
        run(args.root, out, games, spec, plan)
