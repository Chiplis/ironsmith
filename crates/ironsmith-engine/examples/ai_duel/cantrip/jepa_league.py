"""Paired native v125 evaluation. Separate development and held-out schedules."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import os
import random
from collections import defaultdict
import subprocess
import threading
import numpy as np
from arena125 import duel
from search import Inference, Host
from evaluate import jobs, decks, key
from volume import draws
from jepa_features import PASS, CAST, unpack, digest
from jepa_arena import summarize


def unused():
    """Pair unused test mainboards once, independently of models and results."""
    seen = {key(d) for d in decks("train.json") if d["split"] == "train"}
    for _, _, _, file, pair, _ in jobs():
        seen.update(key(decks(file)[i]) for i in pair)
    rng = random.Random(1294)
    matches = []
    for file in ("fresh.json", "shifted.json"):
        by_format = defaultdict(list)
        for i, deck in enumerate(decks(file)):
            identity = key(deck)
            if identity in seen or deck["split"] != "test" or deck["leaders"]:
                continue
            by_format[deck["format"]].append(i)
            seen.add(identity)
        for fmt, ids in sorted(by_format.items()):
            rng.shuffle(ids)
            matches.extend(
                (file, ids[j : j + 2], fmt) for j in range(0, len(ids) - 1, 2)
            )
    rng.shuffle(matches)
    return matches


def panel(group, seed, count):
    if group == "dev":
        matches = [("train.json", p, "train") for p in draws()]
    elif group == "unused":
        matches = unused()
    elif group == "test":
        matches = [(f, p, fmt) for _, _, fmt, f, p, _ in jobs()]
    else:
        raise ValueError("invalid group")
    if not 0 < count <= len(matches):
        raise ValueError("invalid count")
    return [
        (f, p, fmt, seed + 101 * i) for i, (f, p, fmt) in enumerate(matches[:count])
    ]


class Bias:
    def __init__(self, scale):
        self.base = Inference("v125-64.pt")
        self.scale = scale

    def __call__(self, rows):
        out = self.base(rows)
        data = unpack([bytes.fromhex(r["x"]) for r in rows])
        for i, (_, p, _) in enumerate(out):
            cats = data["cats"][i, data["legal"][i]]
            if (cats[:, 8] == CAST).any():
                p[cats[:, 7] == PASS] *= np.exp(-self.scale)
                p /= p.sum()
        return out


class Native:
    """Serialize one request/reply per call across league workers."""

    compact = True

    def __init__(self, exe, weights):
        self.lock = threading.Lock()
        self.cmd = [str(Path(exe).resolve()), weights, digest("names.json")]
        self.proc = None

    def __call__(self, rows):
        result = []
        with self.lock:
            if self.proc is None:
                env = os.environ.copy()
                env.pop("JEPA_AUDIT", None)
                self.proc = subprocess.Popen(
                    self.cmd,
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    text=True,
                    env=env,
                )
            for r in rows:
                if "truth" in r:
                    raise ValueError("hidden labels")
                b = bytes.fromhex(r["x"])
                print(b.hex(), file=self.proc.stdin, flush=True)
                pick = int(self.proc.stdout.readline())
                if not 0 <= pick < b[4]:
                    raise ValueError("invalid native option")
                probs = np.zeros(b[4])
                probs[pick] = 1.0
                result.append((None, probs, None))
        return result

    def close(self):
        if self.proc is not None:
            self.proc.stdin.close()
            self.proc.stdout.close()
            if self.proc.wait():
                raise RuntimeError("native scorer failed")


def load_player(spec, rust=None):
    if spec.endswith(".adv"):
        from jepa_advantage import Challenger

        return Challenger(spec)
    if spec.endswith(".bin"):
        if not rust:
            raise ValueError("pass --rust with the scorer executable")
        return Native(rust, spec)
    if spec.startswith("bias:"):
        return Bias(float(spec.split(":")[1]))
    if spec.endswith(".pt"):
        return Inference(spec)
    from jepa_policy import Policy

    return Policy(spec)


def verify(deal, match, *, native_rival=False, intervention=False):
    file, pair, fmt, seed = match
    if (deal["seed"], deal["file"], tuple(deal["pair"]), deal["format"]) != (
        seed,
        file,
        tuple(pair),
        fmt,
    ):
        raise ValueError("wrong deal")
    if len(deal["games"]) != 2:
        raise ValueError("missing seat")
    for seat, g in enumerate(deal["games"]):
        expected = seat if native_rival else 2
        if g["candidate_seat"] != seat or g["seed"] != seed or g["seat"] != expected:
            raise ValueError("mismatched seats or shuffle")
        # duel() counts prompts on both seats, including ones answered by
        # the engine's base option. Only a network seat can have other stats.
        if native_rival and set(g["stats"][1 - seat]) - {"prompts"}:
            raise ValueError("native v115 seat was controlled externally")
        if intervention:
            action = g["override"]
            if g["stats"][seat].get("changed", 0) != int(action is not None):
                raise ValueError("wrong override count")
            if action is not None and (
                action["actor"] != seat or action["base"] == action["choice"]
            ):
                raise ValueError("invalid override")
            if g["error"] is None and action is None and deal["teacher"] != g["end"]:
                raise ValueError("unmodified line changed")
        if g["error"] is None and (
            g["winner"] not in (0, 1, None) or g["end"]["winner"] != g["winner"]
        ):
            raise ValueError("invalid result")


def audit(out):
    settings = json.loads((out / "settings.json").read_text())
    for file, sha in settings["checksums"].items():
        if digest(file) != sha:
            raise ValueError(f"changed file {file}")
    matches = panel(settings["group"], settings["seed"], settings["count"])
    results = []
    for i, match in enumerate(matches):
        d = json.loads((out / f"{i:03}.json").read_text())
        verify(
            d,
            match,
            native_rival=settings["rival"] == "v115.json",
            intervention=settings["candidate"].endswith(".adv"),
        )
        results.append(d)
    return summarize(results)


def run(
    out,
    candidate,
    rival,
    group,
    seed,
    count,
    workers,
    search,
    lookahead=0,
    rust=None,
    rival_search=0,
    tail=0,
):
    matches = panel(group, seed, count)
    if not 0 <= tail <= count:
        raise ValueError("bad shard size")
    # As in arena125.evaluate, expose only the challenger's seat to Python.
    # The native engine plays the entire other seat with frozen v115.
    native_rival = rival == "v115.json"
    intervention = candidate.endswith(".adv")
    if rival.endswith(".adv") or (intervention and not native_rival):
        raise ValueError("evaluate a single intervention against v115.json")
    if native_rival and (rival_search or lookahead):
        raise ValueError("native v115 cannot use external search")
    players = [
        load_player(candidate, rust),
        None if native_rival else load_player(rival, rust),
    ]
    budgets = [search, lookahead, rival_search]
    if min(budgets) < 0 or sum(b > 0 for b in budgets) > 1:
        raise ValueError("choose one search method")
    if any(
        getattr(player, "compact", False)
        and (search or lookahead or (i == 1 and rival_search))
        for i, player in enumerate(players)
    ):
        raise ValueError("compact policy has no search heads")
    out.mkdir(parents=True, exist_ok=True)
    settings = dict(
        candidate=candidate,
        rival=rival,
        group=group,
        seed=seed,
        count=count,
        search=search,
        adapter="serve-policy-full125",
        checksums={
            f: digest(f)
            for f in (
                "actor",
                "v115.json",
                "names.json",
                "v125-64.pt",
                *candidate.split("@"),
                *rival.split("@"),
            )
            if Path(f).is_file()
        },
    )
    if lookahead or rival_search:
        from jepa_lookahead import play as rollout
    if lookahead:
        settings["lookahead"] = lookahead
    if rival_search:
        settings["rival_search"] = rival_search
    if rust:
        settings["checksums"][rust] = digest(rust)
    if group == "unused":
        for f in (
            "fresh.json",
            "shifted.json",
            "focus.json",
            "red.json",
            "train.json",
            "schedule.json",
        ):
            settings["checksums"][f] = digest(f)
    manifest = out / "settings.json"
    if manifest.exists() and json.loads(manifest.read_text()) != settings:
        raise ValueError("cannot mix experiments")
    if not manifest.exists():
        manifest.write_text(json.dumps(settings, indent=2))

    def play(item):
        i, (file, pair, fmt, s) = item
        path = out / f"{i:03}.json"
        if path.exists():
            d = json.loads(path.read_text())
            verify(d, item[1], native_rival=native_rival, intervention=intervention)
            return d
        games = []
        h = Host(file, pair, "115", settings["adapter"])
        try:
            for seat in (0, 1):
                if seat and (group != "unused" or games[0]["error"] is not None):
                    h.close()
                    h = Host(file, pair, "115", settings["adapter"])
                order = players[::-1] if seat else players
                if intervention:
                    players[0].new_game()
                if rival_search:
                    g = rollout(h, order, s, rival_search, puct_seat=1 - seat)
                elif lookahead:
                    g = rollout(h, order, s, lookahead)
                else:
                    g = duel(h, order, s, seat if native_rival else 2, search)
                g["candidate_seat"] = seat
                if intervention:
                    g["override"] = players[0].local.override
                games.append(g)
            if intervention:
                # A game without a deviation is already v115 self-play.
                # If both seats deviated, run a third, unmodified reference.
                teacher = next(
                    (
                        g["end"]
                        for g in games
                        if g["error"] is None and g["override"] is None
                    ),
                    None,
                )
                if teacher is None and all(g["error"] is None for g in games):
                    base = duel(h, [None, None], s, 2, 0)
                    if base["error"]:
                        raise ValueError("reference game failed")
                    teacher = base["end"]
        finally:
            h.close()
        deal = dict(seed=s, pair=pair, file=file, format=fmt, games=games)
        if intervention:
            deal["teacher"] = teacher
        verify(deal, item[1], native_rival=native_rival, intervention=intervention)
        tmp = path.with_suffix(f".{os.getpid()}.tmp")
        tmp.write_text(json.dumps(deal))
        if path.exists():
            if json.loads(path.read_text()) != json.loads(tmp.read_text()):
                raise ValueError("inconsistent replay")
            tmp.unlink()
        else:
            tmp.replace(path)
        print(i, fmt, [g["error"] or g["winner"] for g in games], flush=True)
        return deal

    try:
        with ThreadPoolExecutor(workers) as pool:
            if tail:
                list(pool.map(play, reversed(list(enumerate(matches))[-tail:])))
                return
            results = list(pool.map(play, enumerate(matches)))
    finally:
        for player in players:
            if isinstance(player, Native):
                player.close()
    r = summarize(results)
    r["candidate_wins"] = r.pop("B_wins", 0)
    r["rival_wins"] = r.pop("A_wins", 0)
    r["candidate_score"] = r.pop("B_score", None)
    (out / "summary.json").write_text(json.dumps(r, indent=2))
    print(r)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("candidate")
    p.add_argument(
        "rival",
        nargs="?",
        default="v115.json",
        help="defaults to the frozen Lobby v115 policy",
    )
    p.add_argument("--group", choices=["dev", "test", "unused"], default="dev")
    p.add_argument("--seed", type=int, default=127900000)
    p.add_argument("--count", type=int, default=12)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument(
        "--tail",
        type=int,
        default=0,
        help="assist a full run by processing the last N deals in reverse order",
    )
    p.add_argument("--search", type=int, default=0)
    p.add_argument("--lookahead", type=int, default=0)
    p.add_argument(
        "--rival-search", type=int, default=0, help="PUCT attempts for the rival alone"
    )
    p.add_argument("--rust")
    run(**vars(p.parse_args()))
