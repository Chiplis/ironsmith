"""Replay the fixed-horizon benchmark and share identical sampled probes across policies."""

import argparse
import random
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path

from jepa_adaptive import HORIZONS, simulate, unresolved
from jepa_features import digest
from jepa_intervene import MODE
from jepa_pairwise import checked_gains
from jepa_world_arena import schedule
from jepa_world_play import RULES
from jepa_worlds import (
    Host,
    UNSAMPLEABLE,
    check_root,
    fingerprint,
    manifest,
    read,
    save,
    finish_pair,
)


def validate(root, stages):
    """Reject disappearing worlds, rewritten terminals and premature stops."""
    if not 1 <= len(stages) <= len(HORIZONS):
        raise ValueError("wrong stage count")
    last = None
    for i, stage in enumerate(stages):
        horizon = stage["horizon"]
        a = stage["attempts"]
        if horizon != HORIZONS[i] or not 1 <= len(a) <= 2 * RULES["count"]:
            raise ValueError("bad rollout schedule")
        rng = random.Random(f"v115-worlds:{RULES['stream']}:{fingerprint(root)}")
        if last is not None and (not unresolved(last) or len(a) != len(last)):
            raise ValueError("invalid extension")
        accepted = 0
        for j, item in enumerate(a, 1):
            accepted += int("ends" in item)
            if "rejected" in item and set(item) != {"salt", "rejected"}:
                raise ValueError("malformed rejection")
            stop = (
                accepted == RULES["count"]
                or j == 2 * RULES["count"]
                or item.get("rejected") in UNSAMPLEABLE
            )
            if stop != (j == len(a)):
                raise ValueError("wrong world budget")
        list(checked_gains(root, a))
        for j, item in enumerate(a):
            if item["salt"] != rng.getrandbits(56):
                raise ValueError("changed sample")
            if last is not None:
                old = last[j]
                if ("ends" not in old or "ends" not in item) and item != old:
                    raise ValueError("changed rejection")
                for before, after in zip(old.get("ends", []), item.get("ends", [])):
                    if not before.get("censored") and before != after:
                        raise ValueError("changed terminal")
                    if (
                        before.get("censored")
                        and after.get("turn", before["turn"]) < before["turn"]
                    ):
                        raise ValueError("backwards continuation")
            if "ends" in item:
                copy = dict(salt=item["salt"], ends=item["ends"])
                finish_pair(copy, root["actor"])
                if copy != item:
                    raise ValueError("incorrect rollout status")
                for end in item["ends"]:
                    if any(k in end for k in ("node", "x", "truth")):
                        raise ValueError("invalid saved state")
                    if (
                        end.get("censored")
                        and end["turn"] != root["turn"] + horizon + 1
                    ):
                        raise ValueError("wrong checkpoint")
                    if (
                        "winner" in end
                        and not root["turn"]
                        <= end["turn"]
                        <= root["turn"] + horizon + 1
                    ):
                        raise ValueError("wrong terminal")
        last = a
    if len(stages) < len(HORIZONS) and unresolved(last):
        raise ValueError("missing extension")


def inputs(w, out):
    path = w / "reference/settings.json"
    cfg = json.loads(path.read_text())
    games = schedule(cfg["seed"], cfg["rotation"])
    if (
        cfg["games"] != games
        or cfg["mode"] != MODE
        or any(digest(f) != v for f, v in cfg["checksums"].items())
    ):
        raise ValueError("different reference")
    settings = json.loads((w / "games/settings.json").read_text())
    if (
        settings["reference"] != digest(path)
        or settings["policy"] != digest(w / "fit/paired.adv2")
        or settings["rules"] != RULES
    ):
        raise ValueError("wrong benchmark")
    manifest(
        out / "cache",
        dict(
            benchmark=settings,
            actor=digest(out / "actor-adaptive"),
            horizons=list(HORIZONS),
        ),
    )
    return games


class Deal:
    """Cache by root and legal option, never by the realized game result."""

    def __init__(self, w, out, i, game):
        self.out = out
        self.game = game
        path = w / "reference" / f"{i:03}.json.gz"
        self.ref = read(path)
        self.sha = digest(path)
        old = read(w / "games" / path.name)
        if self.ref["game"] != game or old["game"] != game or self.sha != old["source"]:
            raise ValueError("changed reference")
        self.old = old["plans"]
        self.h = None

    def close(self):
        if self.h:
            self.h.close()

    def probe(self, plan):
        i, m = plan["index"], plan["move"]
        r = self.ref["rows"][i]
        if (
            m["observation"] != fingerprint(r)
            or m["actor"] != r["actor"]
            or m["base"] != r["base"]
        ):
            raise ValueError("misaligned move")
        choice = m["choice"]
        seed = self.game["seed"]
        path = self.out / "cache" / f"{seed}-{i}-{choice}.json.gz"
        key = dict(reference=self.sha, index=i, choice=choice)
        if not path.exists():
            if self.h is None:
                self.h = Host(
                    self.game["file"],
                    self.game["pair"],
                    "115",
                    MODE,
                    actor=self.out / "actor-adaptive",
                )
            root = self.h.ask("seek", seed, 2, i)
            check_root(r, root)
            stages = simulate(self.h, root, choice)
            save(path, dict(key=key, stages=stages))
        item = read(path)
        if item["key"] != key:
            raise ValueError("invalid cache")
        stages = item["stages"]
        validate(r, stages)
        return stages


def replay(w, out, workers):
    games = inputs(w, out)

    def check(i):
        deal = Deal(w, out, i, games[i])
        try:
            for plans in deal.old:
                for p in plans:
                    s = deal.probe(p)
                    if s[0]["attempts"] != p["attempts"]:
                        raise ValueError(("six-turn mismatch", i, p["index"]))
            print("matched", i, flush=True)
        finally:
            deal.close()

    with ThreadPoolExecutor(workers) as pool:
        list(pool.map(check, range(len(games))))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("w", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=6)
    replay(**vars(p.parse_args()))
