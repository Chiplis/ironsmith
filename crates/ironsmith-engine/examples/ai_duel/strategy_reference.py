"""Compare observed first-seven behavior with the Dec 14, 2026 MyMTGO snapshot.

These are external aggregate diagnostics. The policy has no access to the table.
A local alias alone does not establish a match. Check defining cards too.
"""

from collections import Counter, defaultdict
from pathlib import Path
import argparse
import json
from strategy_pool import identity

# Format, role, local aliases, required cards, kept, sample and public slug.
REFERENCES = [
    (
        "modern",
        "combo",
        ("Esper Goryo", "Instant Reanimator"),
        ("Goryo's Vengeance", "Atraxa, Grand Unifier"),
        1032,
        1493,
        "goryo-reanimator",
    ),
    (
        "modern",
        "ramp",
        ("UrzaTron",),
        ("Eldrazi Temple", "Urza's Tower", "Urza's Power Plant", "Urza's Mine"),
        1513,
        2277,
        "eldrazi-tron",
    ),
    (
        "modern",
        "aggro",
        ("UR Cutter Prowess",),
        ("Cori-Steel Cutter",),
        1294,
        1828,
        "prowess",
    ),
    (
        "pauper",
        "midrange",
        ("Jund Wildfire",),
        ("Cleansing Wildfire",),
        279,
        414,
        "jund-midrange",
    ),
    (
        "pauper",
        "synergy",
        ("Grixis Affinity",),
        ("Myr Enforcer",),
        442,
        639,
        "grixis-affinity",
    ),
    (
        "pauper",
        "tempo",
        ("Dimir Faeries",),
        ("Spellstutter Sprite",),
        815,
        1109,
        "dimir-faeries",
    ),
    (
        "pauper",
        "control",
        ("Dimir Control",),
        ("Counterspell",),
        1537,
        2007,
        "dimir-control",
    ),
]


def compare(data, rows, seed, count):
    decks = data["decks"]
    if len({identity(d) for d in decks}) != len(decks) or count < 1:
        raise ValueError("duplicate deck or invalid sample size")
    groups = defaultdict(Counter)
    for i, (d, r) in enumerate(zip(decks, rows, strict=True)):
        if (
            d["split"] != "test"
            or sum(d["main"].values()) != 60
            or any(d[k] != r[k] for k in ("id", "name", "format"))
            or (i, seed ^ i, count) != (r["index"], r["seed"], r["samples"])
        ):
            raise ValueError("sample or list mismatch")
        matches = [
            j
            for j, (fmt, style, names, cards, *_) in enumerate(REFERENCES)
            if (d["format"], d["style"]) == (fmt, style)
            and d["name"] in names
            and all(d["main"].get(k, 0) > 0 for k in cards)
        ]
        if len(matches) != 1:
            raise ValueError(f"cannot match {d['id']} {d['name']}")
        j = matches[0]
        role = REFERENCES[j][1]
        if role == "combo" and d["main"]["Goryo's Vengeance"] < 2:
            raise ValueError("opener disabled")
        v37 = r["kept"]
        v41 = r["reanimator"] if role == "combo" else v37
        if not all(type(n) == int and 0 <= n <= count for n in (v37, v41)):
            raise ValueError("invalid keep count")
        groups[j].update(lists=1, samples=count, base=v37, candidate=v41)
    out = {}
    for j, c in groups.items():
        fmt, role, _, _, kept, games, slug = REFERENCES[j]
        out[role] = dict(
            c,
            reference_games=games,
            reference_kept=kept,
            reference_rate=kept / games,
            base_rate=c["base"] / c["samples"],
            candidate_rate=c["candidate"] / c["samples"],
            source=f"https://mymtgo.com/metagame/{fmt}/{slug}",
        )
    return out


def prowess_reference(data, rows, seed, count):
    """Compare v46 and pressure-v1 on identical Prowess deals.

    MyMTGO Modern Prowess snapshot retrieved Dec 14, 2026. The two
    denominators differ because opening sizes and land counts have
    different coverage. Omitted land counts stay unclassified.
    """
    rows = list(rows)
    summaries = compare(data, rows, seed, count)
    if "aggro" not in summaries:
        raise ValueError("missing Prowess decks")
    total = summaries["aggro"]["samples"]
    baseline, candidate = [0] * 8, [0] * 8
    for deck, row in zip(data["decks"], rows, strict=True):
        if deck["style"] != "aggro":
            continue
        if not deck["main"].get("Monastery Swiftspear"):
            raise ValueError("pressure-v1 disabled")
        for key, histogram in [("kept", baseline), ("prowess", candidate)]:
            values = row[key + "_by_lands"]
            if (
                len(values) != 8
                or any(type(v) != int or v < 0 for v in values)
                or type(row[key]) != int
                or sum(values) != row[key]
                or row[key] > count
            ):
                raise ValueError("invalid histogram")
            for index, value in enumerate(values):
                histogram[index] += value
        if any(x > y for x, y in zip(row["prowess_by_lands"], row["kept_by_lands"])):
            raise ValueError("pressure-v1 added a keep")
    return dict(
        samples=total,
        baseline=baseline,
        candidate=candidate,
        baseline_rate=sum(baseline) / total,
        candidate_rate=sum(candidate) / total,
        reference_kept=1266,
        reference_games=1795,
        reference_rate=1266 / 1795,
        reference_by_lands={1: 287, 2: 556, 3: 332, 4: 77},
        reference_land_total=1254,
        source=summaries["aggro"]["source"],
    )


def wildfire_reference(data, rows, seed, count):
    """Check each eligible Jund pilot against the live opening-size snapshot.

    Use all matching decks in manifest order. The separate human land histogram
    covers 265 observed keeps and omits eleven uncommon land counts.
    """
    decks = data["decks"]
    observed = [i for i, d in enumerate(decks) if d["style"] == "midrange"]
    if not observed or count <= 0 or len(set(identity(d) for d in decks)) != len(decks):
        raise ValueError("invalid deck manifest")
    result = {
        "samples": len(observed) * count,
        "lists": len(observed),
        "source": "https://mymtgo.com/metagame/pauper/jund-midrange",
        "human_kept": 273,
        "human_games": 406,
        "human_rate": 273 / 406,
        "human_land_total": 265,
        "human_by_lands": {2: 103, 3: 91, 4: 60},
    }
    tot = {k: [0] * 8 for k in ["kept", "wildfire"]}
    for i, row in zip(observed, rows, strict=True):
        deck = decks[i]
        if (
            deck["format"] != "pauper"
            or deck["name"] != "Jund Wildfire"
            or deck["split"] != "test"
            or sum(deck["main"].values()) != 60
            or not all(
                deck["main"].get(k, 0) > 0
                for k in [
                    "Cleansing Wildfire",
                    "Ichor Wellspring",
                    "Writhing Chrysalis",
                ]
            )
            or (row["index"], row["seed"], row["samples"]) != (i, seed ^ i, count)
            or any(row[k] != deck[k] for k in ["name", "id", "format"])
        ):
            raise ValueError("wrong pilot or sample")
        for k, h in tot.items():
            hist = row[k + "_by_lands"]
            if (
                len(hist) != 8
                or not all(type(x) == int and x >= 0 for x in hist)
                or type(row[k]) != int
                or sum(hist) != row[k]
                or row[k] > count
                or k == "wildfire"
                and any(hist[x] for x in [0, 1, 5, 6, 7])
            ):
                raise ValueError("invalid keep buckets")
            for m, v in enumerate(hist):
                h[m] += v
    for k, h in tot.items():
        result[k] = dict(by_lands=h, kept=sum(h), rate=sum(h) / result["samples"])
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("manifest", type=Path)
    p.add_argument("samples", type=Path)
    p.add_argument("--seed", type=int, default=37000000)
    p.add_argument("--count", type=int, default=20000)
    args = p.parse_args()
    with args.samples.open() as f:
        print(
            json.dumps(
                compare(
                    json.loads(args.manifest.read_bytes()),
                    map(json.loads, f),
                    args.seed,
                    args.count,
                ),
                indent=2,
                sort_keys=True,
            )
        )
