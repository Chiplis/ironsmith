"""Freeze fresh strategy-stratified test lists from the local deck catalog."""

import argparse
from collections import Counter, defaultdict
from pathlib import Path
import json
import random
import re
from catalog_decks import FORMATS, source, supported
from expand_catalog import read_decks

# Conservative catalog labels. Leave ambiguous lists out of the benchmark.
RULES = {
    "combo": r"\b(combo|storm|doomsday|aluren|lotus field|greasefang|sneak|show and tell|reanimator|omniscience|omni|paradoxical outcome|breach|belcher|balustrade spy|cephalid breakfast|broodscale|painter|fastbond|coveted jewel|oath of druids)\b",
    "midrange": r"\b(midrange|the rock|jund wildfire|mardu synthesizer|esper blink|stoneblade|maverick|nic fit|ponza|jund garden|golgari garden)\b",
    "tempo": r"\b(tempo|delver|terror|faeries|murktide|ninja|ninjas)\b",
    "ramp": r"\b(ramp|urza ?tron|tron|coffers|devotion to green|devotion to simic|amulet titan|valakut)\b",
    "control": r"\b(control|ctrl|ephemerate|gates|fog|landstill)\b",
    "aggro": r"\b(aggro|burn|red deck wins|prowess|infect|weenie white|madness|domain zoo|stompy|offence)\b",
    "synergy": r"\b(affinity|sacrifice|elves|goblins|slivers|tokens|auras|hexproof|landfall|lifegain|angels|dwarves|rally|arclight phoenix|spellementals)\b",
    "prison": r"\b(prison|mud|death & taxes|hatebear|stax|scepter chant)\b",
}


def classify(name):
    for style, pattern in RULES.items():
        if re.search(pattern, name, re.I):
            return style
    return None


def identity(d):
    return tuple(sorted(d["main"].items()))


def prepare(root, binary, prior, output, limit):
    source_map = {}
    used = set()
    for path in prior:
        data = json.loads(path.read_bytes())
        used.update(map(identity, data["decks"]))
        source_map.update(data["cards"])
    pool = defaultdict(list)
    for fmt in FORMATS:
        for entry in read_decks(root / "catalog" / fmt, fmt):
            style = classify(entry["name"])
            if not style or identity(entry) in used:
                continue
            used.add(identity(entry))
            pool[(fmt, style)].append(dict(entry, style=style, split="test"))
    needed = {k for group in pool.values() for d in group for k in d["main"]}
    with (root / "cards.json").open() as f:
        for line in f:
            if not line.lstrip().startswith("{"):
                continue
            card = json.loads(line.strip().rstrip(","))
            if (
                card["name"] in needed
                and card["name"] not in source_map
                and card.get("layout")
                in ("normal", "saga", "class", "leveler", "prototype", "case")
            ):
                source_map[card["name"]] = source(card)
    rng = random.Random(260209)
    checked = set()
    failed = {}
    decks = []
    for (fmt, style), group in sorted(pool.items()):
        rng.shuffle(group)
        group = [d for d in group if all(k in source_map for k in d["main"])]
        selected = []
        while len(selected) < limit:
            valid = [d for d in group if not set(d["main"]) & failed.keys()]
            if not valid:
                break
            names = {d["name"].casefold() for d in selected}
            entry = min(
                valid,
                key=lambda d: (
                    d["name"].casefold() in names,
                    len(set(d["main"]) - checked),
                ),
            )
            pending = sorted(set(entry["main"]) - checked)
            if pending:
                failed.update(supported(binary, {k: source_map[k] for k in pending}))
                checked.update(pending)
                if failed.keys() & set(entry["main"]):
                    continue
            group.remove(entry)
            selected.append(entry)
        print(fmt, style, len(selected), [e["name"] for e in selected], flush=True)
        decks.extend(selected)
    cards = {
        name: source_map[name] for name in sorted({k for d in decks for k in d["main"]})
    }
    print(Counter(d["style"] for d in decks), len(failed), "unavailable cards")
    with output.open("x") as f:
        json.dump(
            dict(cards=cards, decks=decks), f, sort_keys=True, separators=(",", ":")
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("binary", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("prior", type=Path, nargs="+")
    p.add_argument("--limit", type=int, default=3)
    a = p.parse_args()
    prepare(Path.cwd(), a.binary.resolve(), a.prior, a.output, a.limit)
