"""Collect matched action alternatives from fresh training deals in sampled worlds."""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import gzip, json, random
from pathlib import Path
from search import Host
from volume import draws
from jepa_features import unpack, CAST


def continuation(host, world, pick, seat, turn, limit=18):
    # The fallback policy plays out the remainder. Save only observations from
    # the original seat, even while the opponent is making decisions.
    row = world
    for t in range(1, limit + 1):
        row = host.ask("branch", pick, row["node"])
        if "error" in row:
            return None
        if "winner" in row:
            return dict(ply=t, turn=row["turn"], winner=row["winner"], life=row["life"])
        if row["actor"] == seat and row["turn"] > turn:
            return dict(ply=t, turn=row["turn"], x=row["x"], life=row["life"])
        pick = row["base"]
    return None


def sample(host, root, rng, stats):
    x = unpack([bytes.fromhex(root["x"])])
    legal = x["legal"][0]
    cats = x["cats"][0, legal]
    teacher = root["base"]
    choices = [i for i in range(len(cats)) if i != teacher]
    if root["ask"] == "Priority":
        # Avoid repeated binary pass/activation prompts with no spell.
        if not (cats[:, 8] == CAST).any():
            return
        spells = [i for i in choices if cats[i, 8] == CAST]
        if spells and rng.random() < 0.75:
            choices = spells
    alt = rng.choice(choices)
    salt = rng.getrandbits(56)
    world = host.ask("world", salt, {})
    if "error" in world:
        stats["rejected_world"] += 1
        return
    if not world["node"] or world["actor"] != root["actor"] or world["x"] != root["x"]:
        raise ValueError("changed perspective")
    results = []
    for pick in [teacher, alt]:
        child = continuation(host, world, pick, root["actor"], root["turn"])
        if child is None:
            stats["incomplete"] += 1
            return
        results.append(child)
    stats[root["ask"]] += 1
    return dict(
        x=root["x"],
        actor=root["actor"],
        turn=root["turn"],
        ask=root["ask"],
        options=[teacher, alt],
        ends=results,
        salt=salt,
    )


def collect(out, count, workers, seed, per_game):
    out.mkdir(parents=True, exist_ok=True)
    settings = out / "settings.json"
    config = dict(seed=seed, per_game=per_game)
    if settings.exists() and json.loads(settings.read_text()) != config:
        raise ValueError("different run")
    settings.write_text(json.dumps(config))
    panel = draws()

    def game(i):
        path = out / f"{i:04}.json.gz"
        if path.exists():
            return
        pair = panel[i % len(panel)]
        s = seed + 101 * i
        rng = random.Random(s)
        h = Host("train.json", pair, "115", "serve-policy-full125")
        stats = Counter()
        rows = []
        try:
            row = h.ask("start", s, 2)
            for step in range(100):
                if "x" not in row or len(rows) >= per_game:
                    break
                if row["turn"] >= 2 and (
                    row["ask"] != "Priority" or rng.random() < 0.5
                ):
                    item = sample(h, row, rng, stats)
                    if item is not None:
                        rows.append(item)
                row = h.ask("play", row["base"])
        finally:
            h.close()
        tmp = path.with_suffix(".tmp")
        with gzip.open(tmp, "wt", compresslevel=2) as f:
            json.dump(
                dict(seed=s, pair=pair, error=row.get("error"), rows=rows, stats=stats),
                f,
            )
        tmp.replace(path)
        print(i, len(rows), dict(stats), row.get("error"), flush=True)

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(game, range(count)))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=96)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument("--seed", type=int, default=128300000)
    p.add_argument("--per-game", type=int, default=10)
    collect(**vars(p.parse_args()))
