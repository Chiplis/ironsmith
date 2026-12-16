"""Freeze the v14 holdout, then add new training lists and two command-zone formats."""

from catalog_decks import FORMATS, source, supported
from concurrent.futures import ThreadPoolExecutor
from collections import Counter
from pathlib import Path
import json
import sys

COMMAND = ["commander", "paupercommander"]


def read_decks(folder, fmt):
    commander = fmt in COMMAND
    for entry in json.loads((folder / "index.json").read_text())["decks"]:
        d = json.loads((folder / entry["detail"]).read_text())
        main = Counter()
        for row in d["mainboard"]:
            main[row["name"]] += row["count"]
        leaders = [
            item["name"]
            for item in d.get("commander", [])
            for _ in range(item["count"])
        ]
        # The single-commander setup has no pregame partner or background choices.
        if (
            len(leaders) != int(commander)
            or sum(main.values()) != (99 if commander else 60)
            or min(main.values()) < 1
        ):
            continue
        yield dict(
            format=fmt,
            id=d["id"],
            name=d["name"],
            main=dict(sorted(main.items())),
            leaders=leaders,
        )


def key(d):
    return tuple(sorted(d["main"].items())), tuple(d.get("leaders", []))


def expand(binary, prior, dest, root=Path("."), *, fresh_only=False):
    data = json.loads(prior.read_text())
    cards = data["cards"]
    decks = data["decks"]
    existing = {key(d) for d in decks}
    pool = {
        fmt: list(read_decks(root / "catalog" / fmt, fmt)) for fmt in FORMATS + COMMAND
    }
    needed = {
        n for group in pool.values() for d in group for n in [*d["main"], *d["leaders"]]
    }
    sources = {}
    with (root / "cards.json").open() as src:
        for line in src:
            if not line.lstrip().startswith("{"):
                continue
            c = json.loads(line.strip().rstrip(","))
            if c["name"] in needed and c.get("layout") in (
                "normal",
                "saga",
                "class",
                "leveler",
                "prototype",
                "case",
            ):
                sources[c["name"]] = source(c)
    sources.update(cards)
    for fmt, group in pool.items():
        candidates = [
            d
            for d in group
            if key(d) not in existing
            and all(k in sources for k in [*d["main"], *d["leaders"]])
        ]
        candidates.sort(
            key=lambda d: (
                sum(len(sources[k]) * v for k, v in d["main"].items()),
                d["id"],
            )
        )
        print(fmt, len(candidates), flush=True)
        pool[fmt] = candidates
    failed = {}
    checked = set(cards)
    while True:
        sample = []
        seen = set(existing)
        for fmt, candidates in pool.items():
            count = 16 if fmt in COMMAND and not fresh_only else 8
            used = {d["name"].casefold() for d in decks if d["format"] == fmt}
            selected = []
            for distinct in [True, False]:
                for d in candidates:
                    if len(selected) == count:
                        break
                    tag = (d["leaders"][0] if d["leaders"] else d["name"]).casefold()
                    if (distinct and tag in used) or key(d) in seen:
                        continue
                    if any(n in failed for n in [*d["main"], *d["leaders"]]):
                        continue
                    seen.add(key(d))
                    used.add(tag)
                    d["split"] = (
                        "test"
                        if fmt in COMMAND and len(selected) in [1, 5, 9, 13]
                        else "train"
                    )
                    selected.append(d)
            if len(selected) != count:
                raise ValueError(f"insufficient complete mainboards in {fmt}")
            sample += selected
        pending = sorted(
            {k for d in sample for k in [*d["main"], *d["leaders"]]} - checked
        )
        if not pending:
            break
        print("checking", len(pending), flush=True)
        with ThreadPoolExecutor(2) as executor:
            for errors in executor.map(
                lambda keys: supported(binary, {n: sources[n] for n in keys}),
                [pending[::2], pending[1::2]],
            ):
                failed.update(errors)
        checked.update(pending)
    if fresh_only:
        decks.clear()
        for d in sample:
            d["split"] = "test"
    decks.extend(sample)
    for d in sample:
        for k in [*d["main"], *d["leaders"]]:
            cards[k] = sources[k]
    data["expanded_rejections"] = failed
    data["available_single_face"] = {fmt: len(group) for fmt, group in pool.items()}
    print(len(decks), len(cards), len(failed), flush=True)
    dest.write_text(json.dumps(data, ensure_ascii=False, sort_keys=True))


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("prior", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument(
        "--fresh-only",
        action="store_true",
        help="Select eight new evaluation lists per format and omit all earlier decks.",
    )
    opts = parser.parse_args()
    expand(opts.binary, opts.prior, opts.dest, fresh_only=opts.fresh_only)
