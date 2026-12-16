"""Recover only adjacent, same-seat priority actions for frozen target examples."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from jepa_advantage import records
from jepa_features import digest
from jepa_intervene import MODE
from jepa_worlds import Host, check_root, fingerprint, manifest, save, read


def adjacent(row, prev):
    if prev is None or prev["actor"] != row["actor"] or prev["turn"] != row["turn"]:
        return None
    if prev["ask"] != "Priority":
        return None
    if "truth" in prev:
        raise ValueError("hidden labels")
    return {key: prev[key] for key in ("actor", "turn", "ask", "base", "x")}


def collect(source, dest, workers):
    rows, _ = records(source)
    games = defaultdict(list)
    for r in rows:
        if r["ask"] == "ChooseTarget":
            games[r["seed"]].append(r)
    manifest(dest, dict(source=digest(source / "settings.json"), mode=MODE, schema=1))

    def replay(seed):
        path = dest / f"{seed}.json.gz"
        if path.exists():
            return
        targets = games[seed]
        h = Host("train.json", targets[0]["pair"], "115", MODE)
        try:
            history = {}
            prior, root = None, h.ask("start", seed, 2)
            index = 0
            for r in targets:
                while index < r["i"]:
                    prior, root = root, h.ask(
                        "play" if index else "finish", root["base"]
                    )
                    index += 1
                check_root(r, root)
                history[str(r["i"])] = dict(obs=fingerprint(r), prev=adjacent(r, prior))
            save(path, history)
        finally:
            h.close()

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(replay, games))
    print(len(games), "deals", sum(map(len, games.values())), "targets")


def targets(source, history):
    rows, _ = records(source)
    manifest(
        history, dict(source=digest(source / "settings.json"), mode=MODE, schema=1)
    )
    for r in rows:
        if r["ask"] == "ChooseTarget":
            entry = read(history / f"{r['seed']}.json.gz")[str(r["i"])]
            if entry["obs"] != fingerprint(r):
                raise ValueError("target history mismatch")
            yield r, adjacent(r, entry["prev"])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("dest", type=Path)
    p.add_argument("--workers", type=int, default=5)
    collect(**vars(p.parse_args()))
