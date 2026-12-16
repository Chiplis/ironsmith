"""Recompute the v125 experiment report from matched full games."""

import argparse
from collections import Counter
import csv
import json
from math import comb
from pathlib import Path

import numpy as np
from evaluate import jobs, decks, key
from jepa_features import digest
from jepa_league import audit

PANELS = (
    "bias",
    "dev1",
    "dev2",
    "test1",
    "ablation",
    "search",
    "lookahead",
    "lite-v144",
    "lite-control",
    "plain-v144",
    "native",
    "lite-repeat",
    "control-repeat",
    "extended",
    "unseen",
    "unseen-control",
    "unseen-search",
    "unseen-plain",
)


def interval(scores):
    # Each entry is one matchup, after averaging both seats and any repeats.
    if not len(scores):
        raise ValueError("empty panel")
    boot = np.random.default_rng(125).choice(scores, (10000, len(scores)))
    return dict(
        mean=float(np.mean(scores)),
        interval95=np.quantile(boot.mean(1), [0.025, 0.975]).tolist(),
    )


def sign_probability(won, lost):
    """Two-sided exact sign test conditional on non-tied deals."""
    n = won + lost
    return min(1.0, 2 * sum(comb(n, i) for i in range(min(won, lost) + 1)) / (2**n))


def paired(first, second, difference=False):
    if first.shape != second.shape or first.ndim != 1:
        raise ValueError("unmatched scores")
    keep = np.isfinite(first) & np.isfinite(second)
    a, b = first[keep], second[keep]
    return dict(matchups=len(a), **interval(a - b if difference else (a + b) / 2))


def deck_sensitivity(first, second):
    """Keep all appearances of each mainboard in a single resampling unit."""
    groups = []
    for i, _, _, file, pair, _ in jobs():
        keys = {key(decks(file)[j]) for j in pair}
        ids = {i}
        for existing, indices in groups.copy():
            if keys & existing:
                groups.remove((existing, indices))
                keys |= existing
                ids |= indices
        groups.append((keys, ids))
    scores = (first + second) / 2
    blocks = [scores[sorted(ids)] for _, ids in groups]
    counts = np.array([np.isfinite(s).sum() for s in blocks])
    sums = np.array([np.nansum(s) for s in blocks])
    ix = np.random.default_rng(125).integers(len(blocks), size=(10000, len(blocks)))
    n = counts[ix].sum(1)
    boot = sums[ix].sum(1)[n > 0] / n[n > 0]
    return dict(
        unique_mainboards=sum(len(k) for k, _ in groups),
        components=len(groups),
        cluster_sizes=sorted(counts.tolist()),
        mean=float(np.nanmean(scores)),
        interval95=np.quantile(boot, [0.025, 0.975]).tolist(),
    )


def read_json(path):
    return json.loads(path.read_text())


def inspect_panel(folder):
    result = audit(folder)
    expected = read_json(folder / "summary.json")
    for name, key in [
        ("candidate_wins", "B_wins"),
        ("rival_wins", "A_wins"),
        ("candidate_score", "B_score"),
    ]:
        expected[key] = expected.pop(name)
    if result != expected:
        raise ValueError(f"changed summary in {folder}")
    cfg = read_json(folder / "settings.json")
    scores = []
    stats = [Counter(), Counter()]
    for i in range(cfg["count"]):
        deal = read_json(folder / f"{i:03}.json")
        if any(g["error"] is not None for g in deal["games"]):
            scores.append(np.nan)
            continue
        points = []
        for seat, game in enumerate(deal["games"]):
            points.append(
                0.5 if game["winner"] is None else int(game["winner"] == seat)
            )
            for j in range(2):
                obs = game["stats"][seat ^ j]
                budget = cfg.get("rival_search", 0) * j + cfg["search"]
                if cfg.get("lookahead"):
                    if (
                        obs.get("steps", 0) > cfg["lookahead"]
                        or obs.get("attempts", 0) > 6
                    ):
                        raise ValueError("excess lookahead")
                elif obs.get("attempts", 0) > budget or obs.get("roots", 0) > obs.get(
                    "attempts", 0
                ):
                    raise ValueError("excess search")
                depth = max(stats[j]["max_depth"], obs.get("max_depth", 0))
                stats[j].update(obs)
                if "max_depth" in stats[j]:
                    stats[j]["max_depth"] = depth
        scores.append(sum(points) / 2)
    a = np.array(scores)
    wins = int((a > 0.5).sum())
    losses = int((a < 0.5).sum())
    result.update(
        candidate_wins=result.pop("B_wins"),
        rival_wins=result.pop("A_wins"),
        candidate_score=result.pop("B_score"),
        sweeps=int((a == 1).sum()),
        swept=int((a == 0).sum()),
        split_points=int((a == 0.5).sum()),
        sign_p=sign_probability(wins, losses),
        candidate_stats=stats[0],
        rival_stats=stats[1],
    )
    if cfg["group"] in ("test", "unused"):
        if cfg["group"] == "test":
            labels = np.array([g for _, g, *_ in jobs()][: len(scores)])
        else:
            labels = np.array(
                [
                    read_json(folder / f"{i:03}.json")["format"]
                    for i in range(len(scores))
                ]
            )
        result["groups"] = {
            g: dict(
                deals=int(np.isfinite(a[labels == g]).sum()),
                score=float(np.nanmean(a[labels == g])),
            )
            for g in sorted(set(labels))
            if np.isfinite(a[labels == g]).any()
        }
    return cfg, result, a


def report(root):
    baseline = read_json(Path("results.json"))
    for path, sha in baseline["hashes"].items():
        if digest(path) != sha:
            raise ValueError(f"baseline changed: {path}")
    games = {}
    cfg = {}
    scores = {}
    for name in PANELS:
        cfg[name], games[name], scores[name] = inspect_panel(root / name)
    for i in range(cfg["native"]["count"]):
        file = f"{i:03}.json"
        if read_json(root / "native" / file) != read_json(root / "lite-v144" / file):
            raise ValueError("native and Python games disagree")
    panels = [
        "lite-v144",
        "lite-repeat",
        "lite-control",
        "control-repeat",
        "plain-v144",
        "extended",
    ]
    for name in panels:
        c = cfg[name]
        if (
            c["group"] != "test"
            or c["count"] != 58
            or c["search"]
            or c.get("lookahead")
        ):
            raise ValueError("unexpected compact schedule")
        if c.get("rival_search", 0) != (3 if name == "extended" else 0):
            raise ValueError("unexpected rival budget")
        if "control" not in name and c["rival"] != "v125-144.pt":
            raise ValueError("wrong baseline")
    seeds = [cfg[n]["seed"] for n in panels]
    if seeds != [128500000, 128900000, 128500000, 128900000, 128500000, 129300000]:
        raise ValueError("unmatched shuffles")
    for name, rival in (
        ("unseen", "v125-144.pt"),
        ("unseen-control", str(root / "plain-126.bin")),
        ("unseen-search", "v125-144.pt"),
        ("unseen-plain", "v125-144.pt"),
    ):
        c = cfg[name]
        model = "plain-126.bin" if name == "unseen-plain" else "compact.bin"
        if (
            c["group"] != "unused"
            or c["count"] != 59
            or c["seed"] != 129500000
            or c["rival"] != rival
            or c["candidate"] != str(root / model)
            or c["search"]
            or c.get("rival_search", 0) != (3 if name == "unseen-search" else 0)
            or c.get("lookahead")
        ):
            raise ValueError("wrong unused-deck comparison")
    return dict(
        revision=baseline["revision"],
        panels=games,
        pooled_direct=paired(scores["lite-v144"], scores["lite-repeat"]),
        shared_decks_direct=deck_sensitivity(
            scores["lite-v144"], scores["lite-repeat"]
        ),
        shared_decks_ablation=deck_sensitivity(
            scores["lite-control"], scores["control-repeat"]
        ),
        pooled_ablation=paired(scores["lite-control"], scores["control-repeat"]),
        unseen_future_minus_plain=paired(
            scores["unseen"], scores["unseen-plain"], True
        ),
        unseen_rival_search_minus_direct=paired(
            scores["unseen-search"], scores["unseen"], True
        ),
        matched_difference_against_v144=paired(
            scores["lite-v144"], scores["plain-v144"], True
        ),
    )


def report_v115(root):
    """Verify the native checkpoint and compare the same 59 matchups."""
    import sys

    src = Path(__file__).resolve().parent
    sys.path.insert(0, str(src.parent))
    try:
        from study_checkpoint import reconstruct
    finally:
        sys.path.pop(0)

    lobby = reconstruct(src.parents[3] / "ironsmith-duel-ai", 115)
    if json.dumps(lobby, sort_keys=True) != json.dumps(
        read_json(Path("v115.json")), sort_keys=True
    ):
        raise ValueError("checkpoint differs from the assembled Lobby v115")
    baseline = read_json(Path("results.json"))
    games, scores = {}, {}
    for name, model, seed, budget in [
        ("jepa-v115", str(root / "compact.bin"), 129500000, 0),
        ("plain-v115", str(root / "plain-126.bin"), 129500000, 0),
        ("v125-v115", "v125-144.pt", 129500000, 3),
        ("repeat-v115", str(root / "future-127.bin"), 130100000, 0),
    ]:
        cfg, games[name], scores[name] = inspect_panel(root / name)
        if (
            cfg["rival"] != "v115.json"
            or cfg["candidate"] != model
            or cfg["group"] != "unused"
            or cfg["seed"] != seed
            or cfg["count"] != 59
            or cfg["adapter"] != "serve-policy-full125"
            or cfg["search"] != budget
            or cfg.get("lookahead")
            or cfg.get("rival_search")
        ):
            raise ValueError("unexpected v115 matchup")
        for path, sha in baseline["hashes"].items():
            if path in cfg["checksums"] and cfg["checksums"][path] != sha:
                raise ValueError(f"mismatched v125 input {path}")
    return dict(
        panels=games,
        lobby_v115_sha256=digest("v115.json"),
        pooled_jepa=paired(scores["jepa-v115"], scores["repeat-v115"]),
        jepa_minus_control=paired(scores["jepa-v115"], scores["plain-v115"], True),
        jepa_minus_v125=paired(scores["jepa-v115"], scores["v125-v115"], True),
    )


def write_games(root, panels=PANELS, filename="games.csv"):
    """One row per seat assignment, including excluded games and repeat checks."""
    with (root / filename).open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(
            [
                "panel",
                "index",
                "format",
                "deck_file",
                "deck_0",
                "deck_1",
                "shuffle",
                "candidate_seat",
                "winner",
                "candidate_points",
                "included_pair",
                "turn",
                "candidate_prompts",
                "rival_prompts",
                "candidate_roots",
                "rival_roots",
                "error",
            ]
        )
        for name in panels:
            folder = root / name
            count = read_json(folder / "settings.json")["count"]
            for i in range(count):
                d = read_json(folder / f"{i:03}.json")
                complete = all(g["error"] is None for g in d["games"])
                for g in d["games"]:
                    seat = g["candidate_seat"]
                    candidate, rival = g["stats"][seat], g["stats"][1 - seat]
                    score = 0.5 if g["winner"] is None else int(g["winner"] == seat)
                    writer.writerow(
                        [
                            name,
                            i,
                            d["format"],
                            d["file"],
                            *d["pair"],
                            g["seed"],
                            seat,
                            g["winner"],
                            score if complete else "",
                            int(complete),
                            g["end"].get("turn"),
                            candidate.get("prompts", 0),
                            rival.get("prompts", 0),
                            candidate.get("roots", 0),
                            rival.get("roots", 0),
                            g["error"],
                        ]
                    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument(
        "--v115", action="store_true", help="audit the separate native Lobby comparison"
    )
    args = parser.parse_args()
    root = args.root
    data = report_v115(root) if args.v115 else report(root)
    prefix = "v115-" if args.v115 else ""
    write_games(root, data["panels"], prefix + "games.csv")
    (root / (prefix + "verified.json")).write_text(
        json.dumps(data, indent=2, allow_nan=False) + "\n"
    )
    for name, res in data["panels"].items():
        print(
            name,
            res["candidate_wins"],
            res["rival_wins"],
            res["errors"],
            res["interval95"],
        )
    print({k: v for k, v in data.items() if k != "panels"})
