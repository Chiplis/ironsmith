"""Audit paired deals and summarize the training and evaluation runs."""

from collections import Counter, defaultdict
from pathlib import Path
import csv, json, hashlib
import numpy as np
from network import model, restore, read, PIN
from evaluate import jobs, decks
from build import verify


def stats(games):
    s = Counter()
    for g in games:
        s.update(g["stats"])
    s["max_depth"] = max((g["stats"].get("max_depth", 0) for g in games), default=0)
    s["skipped_both_seats"] = sum(g["end"].get("skipped", 0) for g in games)
    return dict(s)


def summary(pairs):
    completed = [p for p in pairs if all(g["error"] is None for g in p)]
    results = [
        sum(0.5 if g["winner"] is None else int(g["winner"] == g["seat"]) for g in p)
        for p in completed
    ]
    games = [g for p in completed for g in p]
    wins = sum(g["winner"] == g["seat"] for g in games)
    draws = sum(g["winner"] is None for g in games)
    return dict(
        pairs=len(pairs),
        complete_pairs=len(completed),
        wins=wins,
        losses=len(games) - wins - draws,
        draws=draws,
        sweeps=results.count(2),
        splits=results.count(1),
        swept=results.count(0),
        score=sum(results) / len(games) if games else None,
    )


def fit(log):
    first, *epochs = map(json.loads, Path(log).read_text().splitlines())
    return dict(**first, best=min(epochs, key=lambda r: r["loss"]))


def ci(samples):
    if not samples:
        return None
    a = np.array(samples)
    return np.quantile(
        np.random.default_rng(124).choice(a, (20000, len(a))).mean(axis=1),
        [0.025, 0.975],
    ).tolist()


def run():
    verify()
    net = restore("v124-serving.pt")
    assert net.config == model.Config(width=32, ffn=128)
    teacher = list(read("teacher"))
    expert = list(read("experts"))
    out = dict(
        pin=PIN,
        config=model.config_dict(net.config),
        serving_parameters=model.parameters(net),
        training=fit("fit.log"),
        refinement=fit("refine.log"),
    )
    for name, gs in [("teacher", teacher), ("expert", expert)]:
        out[name] = dict(
            games=len(gs),
            errors=Counter(g["error"] for g in gs if g["error"]),
            usable=sum(not g["error"] for g in gs),
            rows=sum(len(g["rows"]) for g in gs if not g["error"]),
        )
    out["expert"]["stats"] = stats(expert)
    out["teacher"]["validation_games"] = sum(
        g["seed"] % 100 == 5 and not g["error"] for g in teacher
    )
    out["teacher"]["skipped"] = sum(g["skipped"] for g in teacher if not g["error"])
    out["sha256"] = {
        f: hashlib.sha256(Path(f).read_bytes()).hexdigest()
        for f in [
            "v124-serving.pt",
            "v124.pt",
            "bootstrap.pt",
            "names.json",
            "texts.json",
            "v115.json",
            "v123.json",
            "train.json",
            "focus.json",
            "shifted.json",
            "red.json",
            "fresh.json",
            "schedule.json",
        ]
    }
    out["matches"] = {}
    scores = {}
    endings = defaultdict(dict)
    records = []
    schedule = list(jobs())
    for folder in sorted(Path(".").glob("v124-vs-*-b*")):
        groups = defaultdict(list)
        formats = defaultdict(list)
        pairs = []
        scores[folder.name] = {}
        for f in sorted(folder.glob("*.json")):
            pair = json.loads(f.read_text())
            i, group, fmt, file, p, seed = schedule[int(f.stem)]
            assert [g["seat"] for g in pair] == [0, 1]
            for g in pair:
                assert (g["group"], g["format"], g["file"], g["pair"], g["seed"]) == (
                    group,
                    fmt,
                    file,
                    p,
                    seed,
                )
                assert folder.name == f"v124-vs-{g['rival']}-b{g['budget']}"
                a = g["seat"] ^ (seed & 1)
                records.append(
                    dict(
                        run=folder.name,
                        deal=i,
                        group=group,
                        format=fmt,
                        seed=seed,
                        seat=g["seat"],
                        deck=decks(file)[p[a]]["name"],
                        opponent_deck=decks(file)[p[a ^ 1]]["name"],
                        winner=g["winner"],
                        result=(
                            "error"
                            if g["error"]
                            else (
                                "draw"
                                if g["winner"] is None
                                else "win" if g["winner"] == g["seat"] else "loss"
                            )
                        ),
                        turn=g["end"].get("turn"),
                        error=g["error"],
                        **g["stats"],
                    )
                )
            if pair[0]["rival"] == "115":
                for g in pair:
                    endings[i, g["seat"]][g["budget"]] = g
            groups[group].append(pair)
            formats[fmt].append(pair)
            pairs.append(pair)
            if all(g["error"] is None for g in pair):
                scores[folder.name][i] = summary([pair])["score"]
        games = [g for pair in pairs for g in pair]
        out["matches"][folder.name] = dict(
            **summary(pairs),
            stats=stats(games),
            errors=Counter(g["error"] for g in games if g["error"]),
            by_group={k: summary(v) for k, v in groups.items()},
            by_format={k: summary(v) for k, v in formats.items()},
            deal_bootstrap_95=ci(list(scores[folder.name].values())),
        )
    a, b = [scores.get(f"v124-vs-115-b{i}", {}) for i in (3, 0)]
    diff = [a[i] - b[i] for i in sorted(a.keys() & b.keys())]
    if diff:
        ok = [
            (pair[3], pair[0])
            for pair in endings.values()
            if 3 in pair and 0 in pair and not (pair[0]["error"] or pair[3]["error"])
        ]
        no_change = [(x, y) for x, y in ok if not x["stats"].get("search_changes")]
        out["search_ablation"] = dict(
            no_search_override=len(no_change),
            no_override_different_end=sum(x["end"] != y["end"] for x, y in no_change),
            search_changed_game_winner=sum(x["winner"] != y["winner"] for x, y in ok),
            flipped_to_win=sum(
                x["winner"] == x["seat"] and y["winner"] != x["seat"] for x, y in ok
            ),
            flipped_to_loss=sum(
                y["winner"] == x["seat"] and x["winner"] != x["seat"] for x, y in ok
            ),
            pairs=len(diff),
            better=sum(x > 0 for x in diff),
            worse=sum(x < 0 for x in diff),
            unchanged=diff.count(0),
            mean=float(np.mean(diff)),
            deal_bootstrap_95=ci(diff),
        )
    Path("results.json").write_text(json.dumps(out, indent=2) + "\n")
    with open("games.csv", "w", newline="") as f:
        writer = csv.DictWriter(
            f, fieldnames=list(dict.fromkeys(k for r in records for k in r))
        )
        writer.writeheader()
        writer.writerows(records)
    for k, v in out["matches"].items():
        print(k, v["complete_pairs"], v["wins"], v["losses"], v["draws"], v["errors"])


if __name__ == "__main__":
    run()
