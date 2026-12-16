"""Compare constructed first-seven frequencies with public player aggregates.

The model receives only a named deck and seven cards. Neither the reference
frequencies nor outcomes go into the native probe. This is a population
comparison and cannot score agreement on a particular human decision.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import random
import subprocess
from tempfile import TemporaryDirectory


def read(path):
    return json.loads(path.read_bytes())


def cases(pool, index, seed, count=1000):
    main = pool["decks"][index]["main"]
    if sum(main.values()) != 60 or min(main.values()) <= 0 or count <= 0:
        raise ValueError("need a complete 60-card main deck and positive sample size")
    deck = [name for name, n in sorted(main.items()) for _ in range(n)]
    rng = random.Random(seed + index)
    return dict(
        list=main,
        cards={name: pool["cards"][name] for name in main},
        hands=[rng.sample(deck, 7) for _ in range(count)],
    )


def count_lands(cards, hand):
    return sum(
        any(
            line.startswith("Type:") and "Land" in line.split()
            for line in cards[name].splitlines()
        )
        for name in hand
    )


def compare(reference, total, kept):
    # Published hand-size and land-count samples have distinct denominators.
    sevens, games = reference["size"]
    recorded = reference["land_n"]
    shown = reference["shown"]
    n = sum(kept.values())
    if (
        not 0 < n <= total
        or not 0 < recorded <= sevens <= games
        or not shown
        or not 0 < sum(shown.values()) <= recorded
        or min(shown.values()) <= 0
        or not set(shown) <= set(map(str, range(8)))
    ):
        raise ValueError("invalid reference or sample")
    delta = [kept.get(int(k), 0) / n - c / recorded for k, c in shown.items()]
    # Pool all bins omitted by the tracker, rather than assigning zero to each.
    distance = (sum(map(abs, delta)) + abs(sum(delta))) / 2
    return dict(
        n=total,
        kept=n,
        rate=n / total,
        gap=n / total - sevens / games,
        lands={str(k): c for k, c in sorted(kept.items())},
        tv=distance,
    )


def tally(counts, pair, lands, by_seat):
    if (
        len(pair) != 2
        or not all(isinstance(x, bool) for x in pair)
        or (not by_seat and pair[0] != pair[1])
    ):
        raise ValueError("invalid record or unexpected seat effect")
    for seat, choice in enumerate(pair):
        if choice:
            counts[seat][lands] += 1


def evaluate(root, fmt, binary=None, destination=None, versions=None, by_seat=False):
    if versions is not None and (
        not versions
        or any(type(v) != int or v <= 0 for v in versions)
        or len(set(versions)) != len(versions)
    ):
        raise ValueError("need distinct checkpoint numbers")
    if fmt == "legacy":
        manifest, ref, folder, seed = "db.json", "tracker.json", "hands", 7870010
    elif fmt == "pauper":
        manifest, ref, folder, seed = (
            "pauper-pool.json",
            "pauper.json",
            "pauper",
            7880010,
        )
    else:
        raise ValueError("unknown pool")
    pool = read(root / manifest)
    out = destination if destination is not None else root / folder
    if binary:
        out.mkdir()
    results = {}
    seen = set()
    for slug, r in read(root / ref)["data"].items():
        arms = versions or (
            [76, 79, 81]
            if slug in ("show-and-tell", "aluren")
            else [76, 81] if fmt == "pauper" else [76]
        )
        counts = {v: [Counter(), Counter()] for v in arms}
        n = 0
        for i in r["ids"]:
            if (
                i in seen
                or pool["decks"][i]["format"] != fmt
                or pool["decks"][i]["split"] != "test"
            ):
                raise ValueError("wrong deck or repeated index")
            seen.add(i)
            sample = cases(pool, i, seed)
            hands = sample["hands"]
            n += len(hands)
            reference_choices = None
            for version in arms:
                result = out / f"{i}-{version}.jsonl"
                if binary:
                    with TemporaryDirectory() as tmp, result.open("x") as f:
                        request = Path(tmp) / "hands.json"
                        request.write_text(json.dumps(sample, ensure_ascii=False))
                        subprocess.run(
                            [
                                binary.resolve(),
                                "probe-openers",
                                request,
                                root / f"v{version}.json",
                            ],
                            stdout=f,
                            check=True,
                            timeout=360,
                        )
                rows = list(map(json.loads, result.read_text().splitlines()))
                if version == 76:
                    reference_choices = rows
                elif (
                    version == 81
                    and reference_choices is not None
                    and rows != reference_choices
                ):
                    raise ValueError("unexpected v81 opening change")
                for h, pair in zip(hands, rows, strict=True):
                    tally(
                        counts[version], pair, count_lands(sample["cards"], h), by_seat
                    )
        results[slug] = dict(
            reference=r["size"][0] / r["size"][1],
            policies={
                str(v): (
                    compare(r, n, c[0])
                    if not by_seat
                    else dict(
                        play=compare(r, n, c[0]),
                        draw=compare(r, n, c[1]),
                        pooled=compare(r, 2 * n, c[0] + c[1]),
                    )
                )
                for v, c in counts.items()
            },
        )
    return results


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    cli.add_argument("root", type=Path)
    cli.add_argument("format", choices=["legacy", "pauper"])
    cli.add_argument("--play", type=Path)
    cli.add_argument("--destination", type=Path)
    cli.add_argument("--versions", type=int, nargs="+")
    cli.add_argument(
        "--by-seat",
        action="store_true",
        help="compare play and draw separately, then pool both calls per hand",
    )
    opt = cli.parse_args()
    print(
        json.dumps(
            evaluate(
                opt.root,
                opt.format,
                opt.play,
                opt.destination,
                opt.versions,
                opt.by_seat,
            ),
            indent=2,
            sort_keys=True,
        )
    )
