"""Matched development games and native replays of the omitted-move experiment."""

import argparse, json
from pathlib import Path
from hashlib import sha256

import torch
import numpy as np

from jepa_campaign import settings
from jepa_features import digest
from jepa_frontier import check, load
from jepa_hand_game import prior, files, matched
from jepa_match import CachedSearch, Watch, play
from jepa_path_player import DEPTH, MARGIN, FLOOR, encode
from jepa_report import interval
from jepa_spare import Spare, POLICY, ARMS, LIMIT, MAX_WIDTH
from jepa_turn import TurnPlanner
from jepa_views import Views, evidence
from jepa_wide_duels import cpu
from jepa_worlds import Host, MODE, fingerprint, read, save, manifest

HERE = Path(__file__).resolve().parent
STEPS = ("start", "play", "finish")


def signature(*args):
    return sha256(
        json.dumps(
            args, sort_keys=True, allow_nan=False, separators=(",", ":")
        ).encode()
    ).hexdigest()


def visible(r):
    return (fingerprint(r), r["actor"], r["turn"], r["base"], r["ask"])


class Live:
    """Replay the live prefix lazily in the path engine. Never use its policy to advance the game."""

    def __init__(self, root, game, folder, encoder):
        self.root, self.game, self.encoder = root, game, encoder
        self.main = CachedSearch(
            Watch(self.open("actor-segments"), segments=True), folder
        )
        self.shadow = None
        self.queue, self.tape = [], []

    def open(self, actor):
        return Host(
            self.game["file"], self.game["pair"], "115", MODE, actor=self.root / actor
        )

    def ask(self, cmd, *args):
        reply = self.main.ask(cmd, *args)
        if cmd in STEPS:
            if "x" in reply:
                self.queue.append((cmd, args, visible(reply)))
        else:
            self.tape.append([signature(cmd, *args), reply])
        return reply

    def sample(self, row, choices, salt, weights):
        if self.shadow is None:
            self.shadow = Watch(self.open("actor-extend"), segments=True)
        for cmd, args, expected in self.queue:
            reply = self.shadow.ask(cmd, *args)
            check(
                "x" in reply and visible(reply) == expected,
                "different path actor prompt",
            )
        self.queue.clear()
        reply = self.shadow.ask("paths", salt, choices, DEPTH, weights)
        if "error" in reply:
            return dict(error=reply["error"])
        return encode(self.encoder, reply, row["turn"], row["actor"], len(choices))

    def close(self):
        try:
            self.main.host.host.close()
        finally:
            if self.shadow is not None:
                self.shadow.host.close()


class Replay:
    """Recompute the policy, using stored simulation evidence and a separate native game."""

    def __init__(self, game, data):
        self.streaming = False
        self.commands = iter(data["tape"])
        self.samples = iter((p, t) for p in data["extra"] for t in p["trials"])
        self.host = Host(game["file"], game["pair"], "115", MODE)

    def ask(self, cmd, *args):
        if cmd == "start":
            return self.host.ask(cmd, *args)
        if cmd in ("play", "finish"):
            # Native finish keeps one live game open. Every subsequent choice
            # (including the opponent's) still comes back through play().
            step = "play" if self.streaming else "finish"
            self.streaming = True
            return self.host.ask(step, *args)
        key, reply = next(self.commands)
        check(key == signature(cmd, *args), "different primary forecast request")
        return reply

    def sample(self, row, choices, salt, weights):
        p, t = next(self.samples)
        check(
            (fingerprint(row), choices, salt, weights)
            == (p["observation"], p["choices"], t["salt"], p["prior"]["weights"]),
            "different path request",
        )
        return dict(error=t["error"]) if "error" in t else t["trace"]

    def finish(self):
        check(
            next(self.commands, None) is None and next(self.samples, None) is None,
            "unused search evidence",
        )


def register(a, out):
    panel = settings("development")
    refs = a / "dev"
    base = a / "resources-segments"
    info = load(base / "settings.json")
    cfg = info["cfg"]
    matched(cfg)
    path = load(a / "path-duels/settings.json")
    fit = a / "path-fit-38/weights/settings.json"
    forecasts = load(a / "resample/settings.json")
    check(
        len(panel["games"]) == 48
        and panel == load(refs / "settings.json")
        and info["schedule"] == digest(refs / "settings.json")
        and panel["checksums"] == path["baseline"]
        and MODE == path["mode"],
        "different development panel",
    )
    check(
        cfg["actor_sha256"] == digest(a / "actor-segments")
        and forecasts["actor"] == digest(a / "actor-extend")
        and forecasts["models"] == path["models"] == evidence(a)
        and cfg["position_sha256"] == path["models"]["position"]
        and forecasts["frozen"]["path-duels"] == digest(a / "path-duels/settings.json")
        and path["weights"] == digest(fit)
        and (
            path["margin"],
            path["minimum"],
            path["depth"],
            path["attempts"],
            path["required"],
        )
        == (MARGIN, FLOOR, DEPTH, 4, 2),
        "different evaluator or native actor",
    )
    manifest(
        out,
        dict(
            schedule=info["schedule"],
            control=digest(base / "settings.json"),
            control_games={
                f.name: digest(f) for f in sorted(base.glob("???-?.json.gz"))
            },
            baseline=panel["checksums"],
            models=path["models"],
            prior=files(a),
            weights=path["weights"],
            actor=cfg["actor_sha256"],
            paths=forecasts["actor"],
            policy=POLICY,
            protocol=dict(
                limit=LIMIT,
                width=MAX_WIDTH,
                depth=DEPTH,
                margin=MARGIN,
                floor=FLOOR,
                draws=2,
                attempts=4,
                arms=list(ARMS),
            ),
            primary="History minus uniform outright wins versus v115. Both seats of all 48 development deals. Draws and errors score zero. Paired 95% bootstrap over deals.",
            secondary="Each arm minus frozen resources-segments. Only extra forecasts change. Preserve main choices, pending plans and search budget. One extra menu per turn and role.",
            resources="Record total process and child CPU, cache hits and path requests. No speed comparison across different cache hits.",
            source={
                f.name: digest(f) for f in HERE.iterdir() if f.suffix in (".py", ".rs")
            },
        ),
    )
    return panel, cfg, load(fit)["models"][POLICY]


def game_run(host, g, seat, player, ref):
    data = play(host, g["seed"], seat, player, ref)
    player.audit()
    data.update(extra=player.extra, spent=player.spent, matchup=g)
    return data


def prefix(control, d):
    first = next(
        (p["index"] for p in d["extra"] if p["chosen"] != p["choices"][0]), None
    )

    def moves(r):
        return [m for m in r["changes"] if first is None or m["index"] <= first]

    original = moves(control)
    revised = moves(d)
    if first is not None:
        check(revised and revised[-1]["index"] == first, "missing first intervention")
        revised = revised[:-1]
    check(original == revised, "changed primary action before first intervention")
    if first is None:
        check(
            control["prompts"] == d["prompts"]
            and all(
                control["end"].get(k) == d["end"].get(k)
                for k in ("winner", "turn", "life", "error")
            ),
            "different unchanged game",
        )


def replay(g, seat, d, player, ref, control):
    start = cpu()
    host = Replay(g, d)
    try:
        actual = game_run(host, g, seat, player, ref)
        host.finish()
    finally:
        host.host.close()
    for k in actual:
        if k not in ("seconds", "end"):
            check(signature(actual[k]) == signature(d[k]), "different replay " + k)
    check(
        all(
            actual["end"].get(k) == d["end"].get(k)
            for k in ("winner", "turn", "life", "error")
        ),
        "different outcome",
    )
    prefix(control, d)
    return dict(
        prompts=actual["prompts"],
        changes=len(actual["changes"]),
        extra=len(actual["extra"]),
        end=actual["end"],
        cpu=round(cpu() - start, 4),
    )


def win(d):
    return int("error" not in d["end"] and d["end"].get("winner") == d["seat"])


def report(rows):
    check(
        len(rows) == 96
        and [(r["deal"], r["seat"]) for r in rows]
        == [(i, s) for i in range(48) for s in (0, 1)],
        "incomplete paired panel",
    )
    arms = (*ARMS, "control")
    won = {arm: np.array([r[arm]["win"] for r in rows]) for arm in arms}

    def summary(x):
        return dict(net=int(x.sum()), **interval(x.reshape(-1, 2).mean(1)))

    def paired(left, right):
        x = won[left] - won[right]
        return dict(gained=int((x > 0).sum()), lost=int((x < 0).sum()), **summary(x))

    return dict(
        primary=paired(*ARMS),
        secondary={k: paired(k, "control") for k in ARMS},
        outcomes={
            k: dict(
                errors=sum(r[k]["error"] for r in rows),
                wins=int(won[k].sum()),
                rate=interval(won[k].reshape(-1, 2).mean(1)),
            )
            for k in arms
        },
        games=rows,
    )


def run(a, register_only=False):
    torch.set_num_threads(1)
    out = a / "spare-dev"
    if not register_only:
        check((out / "settings.json").is_file(), "register before play")
    panel, cfg, weights = register(a, out)
    if register_only:
        return
    plan = digest(out / "settings.json")
    verified = out / "verified"
    verified.mkdir(exist_ok=True)
    model = TurnPlanner(a, cfg)
    sampler = prior(a, cfg)
    encoder = Views(a)
    rows = []
    for i, g in enumerate(panel["games"]):
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(ref["game"] == g, "different game")
        for seat in (0, 1):
            key = f"{i:03}-{seat}"
            control = read(a / "resources-segments" / (key + ".json.gz"))
            check(
                control["matchup"] == g and control["seat"] == seat, "different control"
            )
            row = dict(
                deal=i,
                seat=seat,
                format=g["format"],
                control=dict(win=win(control), error="error" in control["end"]),
            )
            for arm in ARMS if (i + seat) % 2 == 0 else ARMS[::-1]:

                def player():
                    return Spare(
                        model.new(seat), sampler if arm == "history" else None, weights
                    )

                tag = key + "-" + arm
                dest = out / (tag + ".json.gz")
                proof = verified / (tag + ".json")
                if not dest.exists():
                    start = cpu()
                    host = Live(
                        a,
                        g,
                        a
                        / "cache"
                        / cfg["actor_sha256"]
                        / digest(a / "dev/settings.json")
                        / key,
                        encoder,
                    )
                    try:
                        d = game_run(host, g, seat, player(), ref)
                    finally:
                        host.close()
                    d.update(
                        tape=host.tape,
                        hits=host.main.hits,
                        cpu=round(cpu() - start, 4),
                        plan=plan,
                        arm=arm,
                    )
                    save(dest, d)
                d = read(dest)
                check(
                    d["plan"] == plan
                    and d["matchup"] == g
                    and d["seat"] == seat
                    and d["arm"] == arm,
                    "mismatched game",
                )
                h = digest(dest)
                if not proof.exists():
                    info = replay(g, seat, d, player(), ref, control)
                    tmp = proof.with_suffix(".tmp")
                    tmp.write_text(
                        json.dumps(dict(game=h, plan=plan, **info), indent=2)
                    )
                    tmp.replace(proof)
                ok = load(proof)
                check(ok["plan"] == plan and ok["game"] == h, "stale replay")
                row[arm] = dict(
                    win=win(d),
                    error="error" in d["end"],
                    cpu=d["cpu"],
                    replay_cpu=ok["cpu"],
                    hits=d["hits"],
                    menus=len(d["extra"]),
                    attempts=sum(len(p["trials"]) for p in d["extra"]),
                    counts=d["spent"],
                    proof=digest(proof),
                )
                print(
                    tag,
                    ok["prompts"],
                    len(d["extra"]),
                    d["spent"],
                    d["cpu"],
                    ok["cpu"],
                    flush=True,
                )
            rows.append(row)
    result = dict(plan=plan, **report(rows))
    (out / "result.json").write_text(json.dumps(result, indent=2))
    print(result["primary"], result["secondary"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--register-only", action="store_true")
    args = parser.parse_args()
    run(args.root, args.register_only)
