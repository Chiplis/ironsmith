"""Read independent continuation samples. Preserve one training row per fork."""

from collections import Counter
from pathlib import Path
import json


def load(path: Path, manifest_hash, base_hash):
    extra = {}
    categories = {}
    skipped = Counter()
    binaries = set()
    with path.open() as f:
        for r in map(json.loads, f):
            key = tuple(r["pair"]), r["seed"], r["probe"]
            hashes = r["hashes"]
            if (hashes["manifest"], hashes["base"]) != (
                manifest_hash,
                base_hash,
            ) or key in extra:
                raise ValueError("wrong source or duplicate sampled fork")
            binaries.add(hashes["binary"])
            original = r["original"]
            category = "changed" if original[0] != original[1] else "unchanged"
            c = categories.setdefault(category, Counter())
            c["roots"] += 1
            samples = []
            salts = set()
            if r["error"]:
                if r["worlds"]:
                    raise ValueError("failed root with accepted continuations")
                skipped[r["error"][:80]] += 1
            for w in r["worlds"]:
                if w["salt"] in salts:
                    raise ValueError("repeated sample")
                salts.add(w["salt"])
                if w["error"]:
                    skipped[w["error"][:80]] += 1
                    continue
                pair = [w[side]["winner"] for side in ("base", "alt")]
                if any(v not in (None, 0, 1) for v in pair):
                    raise ValueError("invalid continuation")
                samples.append(pair)
                c["pairs"] += 1
                if pair[0] != pair[1]:
                    c["changed_pairs"] += 1
                    if pair == original:
                        c["same_direction"] += 1
                    if pair == original[::-1]:
                        c["opposite_direction"] += 1
            if len(samples) >= 2:
                c["usable"] += 1
                c["ever_changed"] += int(any(x != y for x, y in samples))
                c["all_changed"] += int(all(x != y for x, y in samples))
                c["repeated_direction"] += int(
                    category == "changed" and samples.count(original) >= 2
                )
            else:
                samples = []
            extra[key] = (r["menu"], original, samples)
    if len(binaries) != 1:
        raise ValueError("expected one replay worker")
    return extra, dict(groups=categories, errors=skipped, worker=binaries.pop())


def adjusted(extra, game, branch, menu, points):
    player = menu["p"]
    original = [game["winner"], branch["winner"]]
    value = points(original[1], player) - points(original[0], player)
    if extra is None:
        return value
    key = tuple(game["pair"]), game["seed"], branch["probe"]
    record = extra.pop(key, None)
    if record is None:
        return value
    expected, first, samples = record
    if menu != expected or first != original:
        raise ValueError("mismatched fork or original result")
    # A replay with just one usable new world is too noisy to change a label.
    return (value + sum(points(y, player) - points(x, player) for x, y in samples)) / (
        len(samples) + 1
    )
