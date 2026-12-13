"""Prepare a fixed, stratified sample from the frontend's local deck catalog."""

import collections
import json
import re
import subprocess
import sys
from pathlib import Path

FORMATS = "pauper standard pioneer modern legacy vintage".split()


def source(card):
    lines = []
    for k, label in [("mana_cost", "Mana cost"), ("type_line", "Type")]:
        if card.get(k):
            lines.append(f"{label}: {card[k]}")
    if "power" in card and "toughness" in card:
        lines.append(f"Power/Toughness: {card['power']}/{card['toughness']}")
    for k in ["loyalty", "defense"]:
        if card.get(k):
            lines.append(f"{k.title()}: {card[k]}")
    lines.append(card.get("oracle_text", ""))
    return "\n".join(lines).strip()


def supported(binary, cards):
    """Use the native strict compiler. A failure rejects every list needing that card."""
    remaining = list(sorted(cards))
    failures = {}
    while remaining:
        batch = remaining[:128]
        data = "".join(json.dumps(dict(name=k, text=cards[k])) + "\n" for k in batch)
        proc = subprocess.run(
            [binary, "encode"],
            input=data,
            text=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
            timeout=90,
        )
        if not proc.returncode:
            del remaining[: len(batch)]
            continue
        match = re.search(r"line (\d+):", proc.stderr)
        if not match:
            raise RuntimeError(proc.stderr[-800:])
        n = int(match[1])
        failures[batch[n - 1]] = proc.stderr[-300:]
        del remaining[:n]
    return failures


def prepare(binary, out, root=Path(".")):
    pool = {}
    stats = {}
    names = set()
    for fmt in FORMATS:
        folder = root / "catalog" / fmt
        decks = json.loads((folder / "index.json").read_text())["decks"]
        by_list = {}
        for entry in decks:
            d = json.loads((folder / entry["detail"]).read_text())
            main = collections.Counter()
            for row in d["mainboard"]:
                main[row["name"]] += row["count"]
            if (
                sum(main.values()) != 60
                or min(main.values()) <= 0
                or d.get("commanders")
            ):
                continue
            key = tuple(sorted(main.items()))
            by_list.setdefault(
                key, dict(id=d["id"], name=d["name"], format=fmt, main=dict(key))
            )
            names.update(main)
        pool[fmt] = list(by_list.values())
        stats[fmt] = dict(catalog=len(decks), unique60=len(by_list))
    cards = {}
    with (root / "cards.json").open() as src:
        for line in src:
            if not line.lstrip().startswith("{"):
                continue
            c = json.loads(line.strip().rstrip(","))
            if c["name"] in names and c.get("layout") in (
                "normal",
                "saga",
                "class",
                "leveler",
                "prototype",
                "case",
            ):
                cards[c["name"]] = source(c)
    candidates = {}
    for fmt, decks in pool.items():
        candidates[fmt] = [d for d in decks if d["main"].keys() <= cards.keys()]
        stats[fmt]["single_face"] = len(candidates[fmt])
    needed = {k for decks in candidates.values() for d in decks for k in d["main"]}
    failures = supported(binary, {k: cards[k] for k in needed})
    selected = []
    for fmt, decks in candidates.items():
        valid = [d for d in decks if d["main"].keys().isdisjoint(failures)]
        stats[fmt]["strict"] = len(valid)
        # Favor short rules text within each archetype. Select before running games.
        valid.sort(
            key=lambda d: (
                sum(len(cards[k]) * v for k, v in d["main"].items()),
                d["id"],
            )
        )
        distinct = {}
        for deck in valid:
            distinct.setdefault(deck["name"].casefold(), deck)
        sample = list(distinct.values())[:8]
        for i, d in enumerate(sample):
            d["split"] = "test" if i % 4 in [1, 2] else "train"
        selected.extend(sample)
        stats[fmt]["selected"] = len(sample)
        print(fmt, stats[fmt], [d["name"] for d in sample], flush=True)
    subset = {k: cards[k] for d in selected for k in d["main"]}
    out.write_text(
        json.dumps(
            dict(decks=selected, cards=subset, stats=stats, rejected=failures),
            ensure_ascii=False,
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    prepare(sys.argv[1], Path(sys.argv[2]))
