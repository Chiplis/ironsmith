"""Count actual training observations and check separation by deck contents and seed."""

from pathlib import Path
import hashlib, json, sys
from collections import Counter
from functools import lru_cache

import numpy as np


def check(v, msg):
    if not v:
        raise ValueError(msg)


def read(p):
    return json.loads(p.read_text())


def sha(p):
    with Path(p).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


@lru_cache(maxsize=None)
def corpus(name):
    return read(Path(name))["decks"]


def key(name, i):
    return tuple(sorted(corpus(name)[i]["main"].items()))


def matchup(j):
    return tuple(sorted(key("train.json", i) for i in j["pair"]))


def separation(a, cfg, fit, test):
    decks = {k for j in fit for k in matchup(j)}
    seeds = [s for j in fit for s in j["seeds"]]
    check(
        len(decks) == 72
        and sorted(seeds) == cfg["train_ids"]
        and len(set(seeds)) == 4800,
        "training seeds or lists",
    )
    check(
        not {matchup(j) for j in fit} & {matchup(j) for j in test} and len(test) == 88,
        "train vs check",
    )
    streams = set(seeds) | {s for j in test for s in j["seeds"]}
    check(len(streams) == 5152, "seed reuse")
    panels = {}
    for name in ["dev", "validation", "confirm", "confirm2"]:
        p = a / name / "settings.json"
        meta = read(p)
        d = meta["games"]
        other = set()
        for f in {j["file"] for j in d} | {"v115.json", "train.json", "names.json"}:
            check(sha(f) == meta["checksums"][f], "input checksum")
        for j in d:
            other.update(key(j["file"], i) for i in j["pair"])
        check(not streams & {j["seed"] for j in d}, "reused game seed")
        if name != "dev":
            check(len(other) == 118 and not decks & other, "held deck in training")
        panels[name] = dict(
            schedule=sha(p),
            games=2 * len(d),
            formats=len({j["format"] for j in d}),
            lists=len(other),
            shared_lists=len(decks & other),
            shared_seeds=0,
        )
    return panels


def summarize(counts, ids):
    return dict(**counts, distinct=int(len(np.unique(np.concatenate(ids)))))


def run(a, dest):
    plan = a / "pivotal/settings.json"
    cfg = read(plan)
    for p, h in cfg["files"].items():
        check(sha(a / p) == h, "plan source changed")
    jobs = [
        read(a / "boundaries/settings.json")["jobs"],
        read(a / "bulk-data-1/settings.json")["plan"],
    ]
    base = [(0, i) for i in range(38)] + [(1, i) for i in range(25)]
    extra = [(0, i) for i in range(50, 87)] + [
        (1, i) for i in [*range(25, 38), *range(50, 87)]
    ]
    check(
        sorted(extra) == sorted((b, i) for g in cfg["windows"] for b, i in g),
        "wrong resumed shards",
    )
    fit = [j for b, i in base + extra for j in jobs[b][8 * i : 8 * i + 8]]
    held = jobs[0][704:]
    check(held == cfg["test"], "wrong prediction schedule")
    panels = separation(a, cfg, fit, held)
    root = read(a / "scale-38x25/settings.json")
    original = root["models"]["jepa"]["shards"]
    check(
        original == root["models"]["control"]["shards"] and len(original) == len(base),
        "different warm data",
    )
    for arm, tag in root["names"].items():
        check(sha(a / tag / "model.pt") == cfg["warm"][arm], "wrong weight")
    files = {}
    ids = []
    counts = Counter()
    old = {}
    for n, (b, i) in enumerate(base + extra):
        name = ("card-data-0" if not b else "bulk-data-1") + f"/{i:03}.npz"
        p = a / name
        if n >= len(base) and not p.is_file():
            continue
        hashed = sha(p)
        if n < len(base):
            check(hashed == original[n], p)
        with np.load(p, allow_pickle=False) as data:
            rows = data["examples"]
            tags = data["ids"]
            meta = json.loads(str(data["meta"]))
        eligible = {s for j in jobs[b][i * 8 : i * 8 + 8] for s in j["seeds"]}
        check(
            set(rows["deal"]) <= eligible
            and len(tags) == meta["counts"]["states"]
            and len(rows) == meta["counts"]["examples"],
            "bad source",
        )
        val = dict(
            shards=1,
            examples=len(rows),
            positions=len(tags),
            deals=len(set(rows["deal"])),
            pairs=int((rows["base"] != rows["action"]).sum()),
            rescues=int((rows["winner"] > rows["teacher"]).sum()),
            harms=int((rows["winner"] < rows["teacher"]).sum()),
        )
        counts.update(val)
        files[name] = dict(sha256=hashed, **val)
        ids.append(tags)
        if n == len(base) - 1:
            old = summarize(counts, ids)
            check(
                old["distinct"] == 1138331 and old["examples"] == 1148456,
                "wrong warm totals",
            )
            print("Parent", old, flush=True)
    current = summarize(counts, ids)
    report = dict(
        plan=sha(plan),
        program=sha(__file__),
        panels=panels,
        original=old,
        ready=current,
        pending=150 - len(files),
        shards=files,
    )
    name = a / "pivotal" / dest
    if name.exists():
        check(read(name) == report, "use another snapshot name")
    else:
        name.write_text(json.dumps(report, indent=2) + "\n")
    print("Available", current, report["pending"], "pending", flush=True)


if __name__ == "__main__":
    dest = sys.argv[2]
    check(
        Path(dest).name == dest
        and dest.startswith("inventory-")
        and dest.endswith(".json"),
        "use an inventory filename",
    )
    run(Path(sys.argv[1]), dest)
