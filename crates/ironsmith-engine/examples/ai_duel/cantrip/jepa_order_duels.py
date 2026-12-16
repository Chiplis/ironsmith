"""Paired whole-game test of continuation thresholds, with independent native replays."""

from pathlib import Path
from collections import Counter
import argparse, json, sys
import torch
import numpy as np

from jepa_order_player import Player, ARMS, HEADER, prefix, projection, cost
from jepa_frontier import check, load
from jepa_features import digest
from jepa_campaign import settings, score
from jepa_campaign_report import audit
from jepa_hand_game import prior
from jepa_match import Watch, play
from jepa_path_player import BUDGET, MARGIN, FLOOR, Search
from jepa_resample import FIVE
from jepa_report import interval
from jepa_views import evidence
from jepa_wide_duels import cpu
from jepa_worlds import read, save, manifest, Host, MODE

HERE = Path(__file__).resolve().parent
SOURCE = ("jepa_order_player.py", "jepa_order_duels.py", "test_jepa_order_player.py")
OUT = "order-duels"


def register(a):
    panel = settings("development")
    folder = a / OUT
    check(
        panel == load(a / "dev/settings.json")
        and len(panel["games"]) == 48
        and len({g["format"] for g in panel["games"]}) == 6,
        "wrong development panel",
    )
    check(
        all(digest(k) == v for k, v in panel["checksums"].items()),
        "teacher environment",
    )
    names = (
        "dev/settings.json",
        "path-duels/settings.json",
        "hand-dev/settings.json",
        "hand-refit/result.json",
        "hand-refit/history.pt",
        "hand-refit/settings.json",
        "path-fit-38/weights/settings.json",
        "hand-panel/settings.json",
        "resample/settings.json",
        "symmetric/result.json",
        "symmetric/votes/settings.json",
        "actor-extend",
    )
    inputs = {k: digest(a / k) for k in names}
    fixed = load(a / "path-duels/settings.json")
    history = load(a / "hand-dev/settings.json")
    trained = load(a / "resample/settings.json")
    check(
        fixed["models"] == trained["models"] == evidence(a)
        and fixed["weights"] == inputs["path-fit-38/weights/settings.json"]
        and fixed["development"] == history["schedule"] == inputs["dev/settings.json"]
        and fixed["mode"] == panel["mode"] == MODE,
        "unmatched player",
    )
    check(
        trained["actor"] == inputs["actor-extend"]
        and fixed["baseline"] == panel["checksums"]
        and (fixed["budget"], fixed["margin"], fixed["minimum"])
        == (BUDGET, MARGIN, FLOOR),
        "policy mismatch",
    )
    check(
        history["cfg"]["history_sha256"] == inputs["hand-refit/history.pt"]
        and load(a / "hand-panel/settings.json")["refit"]
        == inputs["hand-refit/result.json"]
        and load(a / "symmetric/result.json")["votes"]
        == inputs["symmetric/votes/settings.json"],
        "wrong history",
    )
    # Freeze imports separately from the active checkout.
    base = a / "v81"
    sources = {k: digest(HERE / k) for k in SOURCE}
    library = {
        p.name: digest(p)
        for p in sorted(base.glob("*.py"))
        if not p.name.startswith("test_")
    }
    for name, sha in {**history["cfg"]["code_sha256"], **trained["sources"]}.items():
        if name in library:
            check(library[name] == sha, "library changed " + name)
    for name, module in tuple(sys.modules.items()):
        if name + ".py" in library and hasattr(module, "__file__"):
            check(
                digest(module.__file__) == library[name + ".py"],
                "unfrozen import " + name,
            )
    check(
        library["jepa_path_player.py"] == digest(a / "v90/jepa_path_player.py"),
        "incompatible path scoring",
    )
    manifest(
        folder,
        dict(
            inputs=inputs,
            code=sources,
            library=library,
            baseline=panel["checksums"],
            models=fixed["models"],
            arms=list(ARMS),
            games=96,
            depth=5,
            width=12,
            budget=BUDGET,
            margin=MARGIN,
            floor=FLOOR,
            attempts=4,
            required=2,
            control_stop=MARGIN / 2,
            primary="Symmetric minus original outright win rate on both seats of 48 development deals against v115. Count draws and engine errors as nonwins. Percentile bootstrap of 48 seat pairs, 10000 draws.",
            design="Both arms score the full broad menu on one common world per draw using the hand refit. Advance five boundaries with the frozen static-5 evaluator. Up to four attempts. Only the first-draw continuation threshold changes. Final selection and teacher fallback are identical.",
            reuse="Run symmetric first. Replay the original using a prefix of each of the same trials only up to the first different action. Share an identical complete game only after verifying every decision. Independently replay every distinct completed trajectory in the frozen v115 actor with no simulation.",
            scope="Reused development deals. No validation, confirmation, or training on game outcomes. Never join partial win rates. CPU sums both actors and the driver, with prompt counts per arm.",
        ),
    )
    return (
        folder,
        panel,
        load(a / "path-fit-38/weights/settings.json")["models"][FIVE],
        history["cfg"],
    )


class Native:
    """The unmodified actor's streaming interface accepts only live decisions."""

    def __init__(self, host):
        self.host = host
        self.first = True

    def ask(self, cmd, *args):
        if cmd == "start":
            return self.host.ask(cmd, *args)
        check(cmd in ("play", "finish"), "live replay attempted a forecast")
        send = "finish" if self.first else "play"
        self.first = False
        return self.host.ask(send, *args)


def run_one(a, ref, seat, arm, search, belief, record=None, replay=False):
    g = ref["game"]
    start = cpu()
    opts = {} if replay else {"actor": a / "actor-extend"}
    h = Host(g["file"], g["pair"], "115", MODE, **opts)
    try:
        player = Player(seat, arm, search, belief, record, replay)
        result = play(
            Native(h) if replay else Watch(h, segments=True),
            g["seed"],
            seat,
            player,
            ref,
        )
    finally:
        h.close()
    result.pop("seconds")
    result["cost"] = cost(result["probes"])
    audit(result, g, seat)
    if replay:
        check(len(record) == len(result["probes"]), "unvisited forecast")
    return result, cpu() - start


def same_game(x, y):
    check(
        all(
            x[k] == y[k]
            for k in ("prompts", "changes", "seat", "seed", "probes", "cost")
        )
        and all(
            x["end"].get(k) == y["end"].get(k)
            for k in ("turn", "life", "winner", "error")
        ),
        "native result mismatch",
    )


def consistency(games, weights):
    """Check the complete common prefix, including the first different decision."""
    left, right = (games[k] for k in ARMS)
    shared = 0
    for p, q in zip(left["probes"], right["probes"]):
        check(
            all(p[k] == q[k] for k in HEADER) and q == prefix("original", p, weights),
            "unpaired trial",
        )
        shared += len(q["trials"])
        if p["chosen"] != q["chosen"]:
            return shared, p["index"]
    check(projection(left, weights) == right, "inconsistent shared game")
    return shared, None


def pair(a, ref, seat, search, belief):
    sym, orig = ARMS
    left, s = run_one(a, ref, seat, sym, search, belief)
    right = projection(left, search.weights)
    u = 0.0
    if right is None:
        right, u = run_one(a, ref, seat, orig, search, belief, left["probes"])
    games = {sym: left, orig: right}
    shared, split = consistency(games, search.weights)
    seconds = 0.0
    repeats = []
    for k in ARMS if split is not None else (sym,):
        current = games[k]
        if "error" in current["end"]:
            continue
        observed, dt = run_one(a, ref, seat, k, search, belief, current["probes"], True)
        same_game(current, observed)
        seconds += dt
        repeats.append(k)
    return dict(
        games=games,
        shared_draws=shared,
        first_difference=split,
        verified=repeats,
        simulation_cpu=s + u,
        replay_cpu=seconds,
    )


def report(results, plan, panel, weights, hashes):
    check(len(results) == 96 and len(hashes) == 96, "no partial comparison")
    rows = {k: [] for k in ARMS}
    counts = {k: Counter() for k in ARMS}
    observed = Counter()
    for i, data in enumerate(results):
        seat = i % 2
        game = panel["games"][i // 2]
        check(data["plan"] == plan, "mixed plans")
        games = data["games"]
        shared, split = consistency(games, weights)
        check(
            (shared, split) == (data["shared_draws"], data["first_difference"]),
            "changed divergence",
        )
        expected = [
            k
            for k in (ARMS if split is not None else ARMS[:1])
            if "error" not in games[k]["end"]
        ]
        check(data["verified"] == expected, "missing native replay")
        observed.update(
            dict(
                different_games=int(split is not None),
                shared_draws=shared,
                native_replays=len(expected),
                simulation_cpu=data["simulation_cpu"],
                replay_cpu=data["replay_cpu"],
            )
        )
        for arm in ARMS:
            g = games[arm]
            for p in g["probes"]:
                check(prefix(arm, p, weights) == p, "wrong stopping time")
            check(
                cost(g["probes"]) == g["cost"] and len(g["probes"]) <= BUDGET,
                "wrong cost",
            )
            counts[arm].update(g["cost"])
            rows[arm].append(audit(g, game, seat))
    won = lambda r: int(not r["error"] and r["winner"] == r["seat"])
    wins = {k: np.array(list(map(won, g))) for k, g in rows.items()}
    delta = wins["symmetric"] - wins["original"]
    check(
        observed["different_games"] >= np.count_nonzero(delta), "unexplained outcomes"
    )
    return dict(
        plan=plan,
        files=hashes,
        work=observed,
        methods={
            k: dict(
                score=score(rows[k]),
                cost=counts[k],
                by_format={
                    f: score([r for r in rows[k] if r["format"] == f])
                    for f in sorted({r["format"] for r in rows[k]})
                },
                seat_wins=[int(wins[k][s::2].sum()) for s in (0, 1)],
            )
            for k in ARMS
        },
        primary=dict(
            gained=int((delta > 0).sum()),
            lost=int((delta < 0).sum()),
            **interval(delta.reshape(-1, 2).mean(1)),
        ),
        scope="Same six-format development deals. No independent confirmation.",
    )


def run(a, register_only=False, limit=0):
    torch.set_num_threads(1)
    folder, panel, weights, cfg = register(a)
    if register_only:
        return
    plan = digest(folder / "settings.json")
    s = Search(a, weights)
    belief = prior(a, cfg)
    results = []
    hashes = {}
    for i, g in enumerate(panel["games"]):
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(ref["game"] == g, "different reference")
        for seat in (0, 1):
            path = folder / f"{i:03}-{seat}.json.gz"
            if not path.is_file():
                print("start", i, seat, flush=True)
                record = pair(a, ref, seat, s, belief)
                save(path, dict(plan=plan, **record))
                print(
                    "done",
                    i,
                    seat,
                    len(record["verified"]),
                    round(record["simulation_cpu"], 3),
                    round(record["replay_cpu"], 3),
                    flush=True,
                )
            hashes[path.name] = digest(path)
            r = read(path)
            check(r["plan"] == plan, "changed game")
            results.append(r)
            if limit and len(results) >= limit and len(results) < 96:
                return
    check(register(a)[1] == panel, "changed run")
    summary = report(results, plan, panel, weights, hashes)
    target = folder / "result.json"
    if target.exists():
        check(load(target) == summary, "changed summary")
    else:
        target.write_text(json.dumps(summary, indent=2, allow_nan=False) + "\n")
    print(summary["primary"], flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("--register-only", action="store_true")
    p.add_argument(
        "--limit",
        type=int,
        default=0,
        help="Stop after this many seats, never score partial results.",
    )
    args = p.parse_args()
    run(args.root, args.register_only, args.limit)
