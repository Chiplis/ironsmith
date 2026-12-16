"""Attribute changes across development players, replaying each unique prefix once."""

import argparse
import csv
import hashlib
import json
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from jepa_advantage import points
from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_match import partial
from jepa_worlds import manifest, read, save


def identify(game, seat, changes):
    # A prefix includes all previous changes, because the same action at
    # the same decision can have a different effect after a different line.
    body = json.dumps([game, seat, changes], sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(body.encode()).hexdigest()


def merge(outcomes, key, end):
    if key in outcomes:
        prior = outcomes[key]
        if "winner" in prior:
            if "winner" in end and any(
                prior.get(k) != end.get(k) for k in ("turn", "life", "winner")
            ):
                raise ValueError("same line, different terminal results")
            return
    outcomes[key] = end


def paths(root, sources, i, seat):
    ref = read(root / "dev" / f"{i:03}.json.gz")
    g = ref["game"]
    outcomes = {identify(g, seat, []): ref["end"]}
    edges = defaultdict(list)
    for source in sources:
        game = read(root / source / f"{i:03}-{seat}.json.gz")
        audit(game, g, seat)
        probes = {p["index"]: p for p in game["probes"]}
        key = identify(g, seat, [])
        for n, move in enumerate(game["changes"], 1):
            previous = key
            key = identify(g, seat, game["changes"][:n])
            edges[key].append((previous, source, n, probes[move["index"]], game))
        merge(outcomes, key, game["end"])
    return g, outcomes, edges


def summarize(g, seat, key, items, ends):
    parent, source, n, probe, _ = items[0]
    before, after = ends[parent], ends[key]
    delta = None
    if "winner" in before and "winner" in after:
        delta = points(after["winner"], seat) - points(before["winner"], seat)
    index = probe["choices"].index(probe["chosen"])
    scores = [s["values"] for s in probe["trials"] if "values" in s]
    return dict(
        seed=g["seed"],
        seat=seat,
        format=g["format"],
        prefix=key,
        parent=parent,
        source=source,
        policies=len(items),
        number=n,
        turn=probe["turn"],
        prompt=probe["index"],
        ask=probe["ask"],
        teacher=probe["names"][0],
        challenger=probe["names"][index],
        estimate=sum(v[index] - v[0] for v in scores) / len(scores),
        winner_before=before.get("winner"),
        winner_after=after.get("winner"),
        prior_error=before.get("error"),
        error=after.get("error"),
        gain=delta,
    )


def run(root, out, sources, workers):
    refs = root / "dev"
    plan = settings("development")
    if json.loads((refs / "settings.json").read_text()) != plan:
        raise ValueError("requires the development panel")
    schedule = digest(refs / "settings.json")
    if not sources or len(sources) != len(set(sources)):
        raise ValueError("expected distinct source players")
    checksums = []
    for source in sources:
        f = root / source
        if json.loads((f / "settings.json").read_text())[
            "schedule"
        ] != schedule or json.loads((f / "result.json").read_text())[
            "games"
        ] != 2 * len(
            plan["games"]
        ):
            raise ValueError("requires complete development trials")
        checksums.append([source, digest(f / "settings.json"), digest(f / "games.csv")])
    manifest(
        out,
        dict(
            teacher=digest("actor"),
            sources=checksums,
            schedule=schedule,
            code=digest(__file__),
            replay=digest(Path(__file__).with_name("jepa_match.py")),
        ),
    )
    cache = out / "endpoints"
    cache.mkdir(exist_ok=True)

    def task(job):
        i, seat = divmod(job, 2)
        g, ends, edges = paths(root, sources, i, seat)
        if g != plan["games"][i]:
            raise ValueError("changed development game")
        replayed = 0
        for key, items in edges.items():
            if key in ends:
                continue
            _, _, n, _, data = items[0]
            dest = cache / (key + ".json.gz")
            if not dest.exists():
                end = partial(g, data, n)
                save(dest, dict(key=key, end=end))
            result = read(dest)
            if result["key"] != key:
                raise ValueError("different prefix")
            ends[key] = result["end"]
            replayed += 1
        rows = [summarize(g, seat, k, v, ends) for k, v in edges.items()]
        print(
            i, seat, len(rows), replayed, Counter(r["gain"] for r in rows), flush=True
        )
        return rows

    with ThreadPoolExecutor(workers) as pool:
        rows = [
            r for group in pool.map(task, range(2 * len(plan["games"]))) for r in group
        ]
    with (out / "changes.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    report = dict(
        sources=len(sources),
        changes=sum(r["policies"] for r in rows),
        unique=len(rows),
        replays=len(list(cache.glob("*.json.gz"))),
        outcomes=Counter(
            (
                "unresolved"
                if r["gain"] is None
                else (
                    "gain"
                    if r["gain"] > 0
                    else "harm" if r["gain"] < 0 else "unchanged"
                )
            )
            for r in rows
        ),
    )
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("sources", nargs="+")
    p.add_argument("--workers", type=int, default=2)
    run(**vars(p.parse_args()))
