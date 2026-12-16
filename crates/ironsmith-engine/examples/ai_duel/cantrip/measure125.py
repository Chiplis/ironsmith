"""Audit the two-seat experimental panel. Use every scheduled pair and expose game errors."""

import csv, hashlib, json
from pathlib import Path
from collections import Counter, defaultdict
import numpy as np
from network import restore, read, model, PIN
from evaluate import decks, jobs
from report import summary, ci
from scale125 import WIDTHS


def inspect(folder, result, used):
    totals = Counter()
    errors = Counter()
    formats = Counter()
    families = Counter()
    seeds = set()
    for game in read(folder):
        seed = game["seed"]
        assert seed not in used and seed not in seeds
        seeds.add(seed)
        pair = game["pair"]
        left, right = [decks("train.json")[j] for j in pair]
        assert (
            left["format"] == right["format"]
            and left["split"] == right["split"] == "train"
        )
        totals["attempted"] += 1
        if game["error"]:
            errors[game["error"]] += 1
            continue
        totals["completed"] += 1
        valid = folder == "teacher" and seed < 125004800 and seed % 100 == 5
        if valid:
            totals["validation_games"] += 1
        formats[left["format"]] += 1
        for r in game["rows"]:
            totals["validation" if valid else "train"] += 1
            totals["events"] += bool(r["events"])
            totals["factored"] += r["factored"]
            totals["abilities"] += bool(r["activations"])
            totals["alternative"] += "alternative" in r
            totals["sequence"] += "sequence" in r
            totals["prior_choice"] += r.get("sequence", 0) > 0
            families[r["ask"]] += 1
            if folder == "experts16":
                assert "truth" not in r
                totals["visits"] += sum(r["visits"])
                totals["explored_choices"] += sum(n > 0 for n in r["visits"])
        totals["encoding_skips"] += game.get("skipped", game["end"].get("skipped", 0))
    used.update(seeds)
    result[folder] = dict(totals, errors=errors, by_format=formats, by_prompt=families)


def metric(games):
    pairs = defaultdict(list)
    for g in games:
        pairs[g["seed"]].append(g)
    values = list(pairs.values())
    assert all([g["seat"] for g in p] == [0, 1] for p in values)
    out = summary(values)
    points = [
        summary([p])["score"] for p in values if all(g["error"] is None for g in p)
    ]
    out["paired_interval"] = ci(points)
    return out


def main():
    training = json.loads(Path("training.json").read_text())
    bridge = json.loads(Path("bridge.json").read_text())
    totals = {}
    used = set()
    for folder in ["teacher", "experts16", "bridge"]:
        inspect(folder, totals, used)
    assert totals["teacher"]["train"] == training["training"]
    assert totals["teacher"]["validation"] == training["validation"]
    assert totals["experts16"]["train"] == training["expert"]
    assert totals["bridge"]["train"] == bridge["added"]
    assert [totals[k]["attempted"] for k in ("teacher", "experts16", "bridge")] == [
        training["shards"] * 6,
        training["expert_games"],
        48,
    ]
    out = dict(
        revision=PIN,
        corpus=totals,
        initial=training["before"],
        refined=training["after"],
        validation=bridge["results"],
        by_choice=json.loads(Path("agreement.json").read_text()),
        cpu=json.loads(Path("cpu.json").read_text()),
        matches={},
        hashes={},
    )
    files = [
        "names.json",
        "v115.json",
        "v124.pt",
        "train.json",
        "shifted.json",
        "focus.json",
        "red.json",
        "fresh.json",
        "schedule.json",
        "texts.json",
    ]
    rows = []
    paired = {}
    jobs12 = list(jobs())[:12]
    for width in WIDTHS:
        name = f"v125-{width}"
        files.append(name + ".pt")
        net = restore(name + ".pt")
        assert net.config == model.Config(width=width, ffn=4 * width)
        assert model.parameters(net) == bridge["results"][str(width)]["parameters"]
        for rival in ("115", "124"):
            folder = Path(name + "-vs-" + rival)
            record = []
            counters = Counter()
            errors = Counter()
            paired[width, rival] = {}
            assert len(list(folder.glob("*.json"))) == len(jobs12)
            for i, group, fmt, file, pair, _ in jobs12:
                games = json.loads((folder / f"{i:03}.json").read_text())
                assert [g["seat"] for g in games] == [0, 1]
                for g in games:
                    assert (
                        g["seed"],
                        g["group"],
                        g["format"],
                        g["file"],
                        g["pair"],
                        g["model"],
                        g["rival"],
                    ) == (125800000 + 101 * i, group, fmt, file, pair, name, rival)
                    assert g["seed"] not in used
                    seat = g["seat"]
                    s = g["stats"][seat]
                    other = g["stats"][1 - seat]
                    assert s.get("attempts", 0) <= 3 and other.get("attempts", 0) <= (
                        3 if rival == "124" else 0
                    )
                    counters.update(s)
                    if g["error"]:
                        errors[g["error"]] += 1
                    deckidx = seat ^ (g["seed"] & 1)
                    rows.append(
                        dict(
                            model=name,
                            opponent="v" + rival,
                            deal=i,
                            seed=g["seed"],
                            seat=seat,
                            format=fmt,
                            panel=group,
                            deck=decks(file)[pair[deckidx]]["name"],
                            against=decks(file)[pair[1 - deckidx]]["name"],
                            winner=g["winner"],
                            error=g["error"],
                            turn=g["end"].get("turn"),
                            result=(
                                "error"
                                if g["error"]
                                else (
                                    "draw"
                                    if g["winner"] is None
                                    else "win" if g["winner"] == seat else "loss"
                                )
                            ),
                            rival_roots=other.get("roots", 0),
                            **s,
                        )
                    )
                    record.append(g)
                if all(g["error"] is None for g in games):
                    paired[width, rival][i] = summary([games])["score"]
            counters["max_depth"] = max(
                g["stats"][g["seat"]].get("max_depth", 0) for g in record
            )
            out["matches"][folder.name] = dict(
                **metric(record),
                stats=counters,
                errors=errors,
                groups={
                    k: metric([g for g in record if g["group"] == k])
                    for k in ("focus", "broad")
                },
            )
    out["width_differences"] = {}
    for rival in ("115", "124"):
        for w in [64, 144]:
            x, y = paired[w, rival], paired[32, rival]
            diff = [x[i] - y[i] for i in sorted(x.keys() & y.keys())]
            out["width_differences"][f"{w}-32_vs_{rival}"] = dict(
                n=len(diff),
                difference=float(np.mean(diff)) if diff else None,
                interval=ci(diff),
            )
    for path in files:
        out["hashes"][path] = hashlib.sha256(Path(path).read_bytes()).hexdigest()
    Path("results.json").write_text(json.dumps(out, indent=2, sort_keys=True) + "\n")
    with open("games.csv", "w", newline="") as f:
        w = csv.DictWriter(
            f, fieldnames=list(dict.fromkeys(k for r in rows for k in r))
        )
        w.writeheader()
        w.writerows(rows)
    for k, v in out["matches"].items():
        print(k, v["wins"], v["losses"], v["draws"], v["errors"])


if __name__ == "__main__":
    main()
