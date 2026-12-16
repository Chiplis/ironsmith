"""Log v115 and single-action alternatives on training decklists only."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
from pathlib import Path
import subprocess

from jepa_boundaries import check, schedule, MODE as REFERENCE
from jepa_features import digest
from jepa_worlds import manifest, read, save

MODE = "deltas-policy-full125"


def source(root, batch):
    folder = root / "boundaries"
    cfg = json.loads((folder / "settings.json").read_text())
    if (
        not 0 <= batch < 16
        or cfg["mode"] != REFERENCE
        or cfg["jobs"] != schedule(4)
        or any(digest(f) != v for f, v in cfg["files"].items())
        or cfg["actor"] != digest(root / "actor-boundary")
    ):
        raise ValueError("unexpected reference games")
    return dict(
        mode=MODE,
        batch=batch,
        actor=digest(root / "actor-cards"),
        reference=digest(folder / "settings.json"),
        collector=digest(__file__),
        scheduler=digest(Path(__file__).with_name("jepa_boundaries.py")),
    )


def jobs(batch):
    plan = schedule(4)
    for job in plan:
        job["seeds"] = [s + batch * 1_000_000 for s in job["seeds"]]
    return plan


def menu(row):
    head = bytes.fromhex(row["x"][:12])
    if (
        "truth" in row
        or row["actor"] not in (0, 1)
        or len(head) != 6
        or head[0] != 4
        or head[5]
        or not 0 <= row["base"] < head[4]
    ):
        raise ValueError("invalid training prompt")
    return head[4]


def check_game(game, job, seed, original=None):
    check(game, job, seed)
    if original is not None and any(game.get(k) != v for k, v in original.items()):
        raise ValueError(f"teacher replay changed at seed {seed}")
    branches = game["branches"]
    if len(branches) > 6 or ("winner" not in game["end"] and branches):
        raise ValueError("invalid training branch count")
    total = Counter(games=1, teacher_errors=int("error" in game["end"]))
    if "error" in game["end"]:
        return total
    seen = set()
    for b in branches:
        seat, t, end = b["seat"], b["turn"], b["end"]
        if (
            seat not in (0, 1)
            or t in seen
            or not 1 <= t <= game["end"]["turn"]
            or not 0 <= b["index"] < 160
            or b["base"] == b["other"]
            or ("winner" in end) == ("error" in end)
        ):
            raise ValueError("invalid training change")
        seen.add(t)
        total["branches"] += 1
        if "error" in end:
            if end["error"] == "training menu did not replay":
                raise ValueError("different menu at training fork")
            total["failed"] += 1
            continue
        if end["winner"] not in (None, 0, 1) or end["turn"] < t:
            raise ValueError("invalid branch terminal")
        prompts = [p for p in game["rows"] if p["turn"] == t]
        if (
            b["index"] >= len(prompts)
            or not b["rows"]
            or prompts[b["index"]] != b["rows"][0]
            or b["rows"][0]["actor"] != seat
            or b["rows"][0]["base"] != b["base"]
            or not 0 <= b["other"] < menu(b["rows"][0])
        ):
            raise ValueError("counterfactual root does not match teacher")
        total["complete"] += 1
        total["rescued"] += int(end["winner"] == seat and game["end"]["winner"] != seat)
        total["lost"] += int(end["winner"] != seat and game["end"]["winner"] == seat)
    for line in [game, *branches]:
        if "error" in line["end"]:
            continue
        last = line.get("turn", 1)
        for p in line["rows"]:
            menu(p)
            if not last <= p["turn"] <= line["end"]["turn"]:
                raise ValueError("misordered decisions")
            last = p["turn"]
        last = line.get("turn", 1)
        for v in line["turns"]:
            if (
                not last < v["turn"] <= line["end"]["turn"]
                or len(v["x"]) != 2
                or any(not x.startswith("04") for x in v["x"])
            ):
                raise ValueError("invalid boundary pair")
            last = v["turn"]
        total["prompts"] += len(line["rows"])
        total["boundaries"] += 2 * len(line["turns"])
    return total


def collect(root, workers, batch, limit=0):
    cfg = source(root, batch)
    folder = root / f"card-games-{batch}"
    manifest(folder, cfg)
    plan = jobs(batch)

    def play(i):
        job = plan[i]
        originals = (
            read(root / "boundaries" / f"{i:04}.json.gz")
            if batch == 0
            else [None] * len(job["seeds"])
        )
        dest = folder / f"{i:04}.json.gz"
        if dest.exists():
            items = read(dest)
        else:
            result = subprocess.run(
                [
                    root / "actor-cards",
                    MODE,
                    "train.json",
                    *map(str, job["pair"]),
                    "v115.json",
                    "names.json",
                ],
                text=True,
                input="".join(f"{s}\n" for s in job["seeds"]),
                capture_output=True,
                check=True,
            )
            items = [json.loads(line) for line in result.stdout.splitlines()]
        counts = Counter()
        for g, seed, old in zip(items, job["seeds"], originals, strict=True):
            counts.update(check_game(g, job, seed, old))
        if not dest.exists():
            save(dest, items)
        return counts

    totals = Counter()
    count = limit or len(plan)
    with ThreadPoolExecutor(workers) as pool:
        futures = [pool.submit(play, i) for i in range(count)]
        try:
            for i, task in enumerate(as_completed(futures), 1):
                totals.update(task.result())
                if i <= 3 or i % 10 == 0 or i == count:
                    print(i, count, dict(totals), flush=True)
        finally:
            for task in futures:
                task.cancel()
    if count == len(plan):
        (folder / "result.json").write_text(json.dumps(totals, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--batch", type=int, default=0)
    p.add_argument("--limit", type=int, default=0)
    collect(**vars(p.parse_args()))
