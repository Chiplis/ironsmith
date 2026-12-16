"""Find first eligible proposals without selecting games by who won."""

from pathlib import Path
from collections import Counter
import sys, json
from jepa_features import digest
from jepa_deltas import jobs
from jepa_frontier import check, load
from jepa_worlds import read, manifest
from jepa_trick_line import first, purpose
from jepa_boundaries import check as validate

HERE = Path(__file__).resolve().parent


def select(a):
    plan = jobs(0)
    check(plan == load(a / "boundaries/settings.json")["jobs"], "unexpected data")
    folder = a / "card-games-0"
    cfg = load(folder / "settings.json")
    check(
        cfg["batch"] == 0
        and cfg["reference"] == digest(a / "boundaries/settings.json")
        and cfg["mode"] == "deltas-policy-full125",
        "wrong teacher",
    )
    decks = load(Path("train.json"))["decks"]
    texts = load(Path("texts.json"))
    eligible = {
        i
        for i, d in enumerate(decks)
        if d["split"] == "train"
        and any(purpose(texts.get(k, "").lower()) for k in d["main"])
    }
    tasks = {i: j for i, j in enumerate(plan[:192]) if eligible.intersection(j["pair"])}
    check(
        len({tuple(sorted(j["pair"])) for j in plan[:192]}) == 192
        and all(i // 8 < 24 for i in tasks),
        "wrong training range",
    )
    out = a / "trick-training"
    files = [folder / f"{i:04}.json.gz" for i in tasks]
    spec = dict(
        files={
            str(p.relative_to(a)): digest(p)
            for p in files + [folder / "settings.json", a / "boundaries/settings.json"]
        },
        native={
            f: digest(f)
            for f in ("actor", "v115.json", "train.json", "names.json", "texts.json")
        },
        code={
            k: digest(HERE / k)
            for k in (
                "jepa_trick_line.py",
                "jepa_trick_training.py",
                "test_jepa_trick_line.py",
            )
        },
        library={
            k: digest(a / "v90" / k)
            for k in (
                "jepa_features.py",
                "jepa_worlds.py",
                "jepa_distance.py",
                "jepa_deltas.py",
                "jepa_boundaries.py",
                "search.py",
                "jepa_frontier.py",
                "jepa_wide_duels.py",
            )
        },
        design="Scan the first 192 unordered training matchups and four seeds each. Consider only decks with a temporary combat trick or protection spell in the main deck. Both seats, adjusting deck order for the starting seat. Select the first deferral under the visible policy, irrespective of winner. Exclude teacher engine errors.",
        schedule=sorted(tasks),
        decks=sorted({i for j in tasks.values() for i in j["pair"] if i in eligible}),
    )
    manifest(out, spec)
    return out, tasks, set(spec["decks"])


def scan(a):
    out, tasks, eligible = select(a)
    cases = []
    counts = Counter()
    for i, j in tasks.items():
        games = read(a / "card-games-0" / f"{i:04}.json.gz")
        for k, (game, seed) in enumerate(zip(games, j["seeds"], strict=True)):
            validate(game, j, seed)
            for seat in range(2):
                deck = j["pair"][seat ^ (seed & 1)]
                if deck not in eligible:
                    continue
                counts["considered"] += 1
                if "error" in game["end"]:
                    counts["error"] += 1
                    continue
                change = first(game["rows"], seat)
                if change is None:
                    counts["unchanged"] += 1
                    continue
                cases.append(
                    dict(
                        job=i,
                        position=k,
                        deck=deck,
                        pair=j["pair"],
                        format=j["format"],
                        seed=seed,
                        seat=seat,
                        first=change,
                    )
                )
                counts["triggered"] += 1
        if len(cases) and len(cases) % 10 == 0:
            print("scan", i, counts, flush=True)
    check(
        cases and len(set((r["seed"], r["seat"]) for r in cases)) == len(cases),
        "empty or duplicate cases",
    )
    manifest(
        out / "cases",
        dict(source=digest(out / "settings.json"), counts=dict(counts), cases=cases),
    )
    print(
        counts,
        Counter(r["deck"] for r in cases),
        Counter(r["first"]["rule"] for r in cases),
        flush=True,
    )


if __name__ == "__main__":
    scan(Path(sys.argv[1]))
