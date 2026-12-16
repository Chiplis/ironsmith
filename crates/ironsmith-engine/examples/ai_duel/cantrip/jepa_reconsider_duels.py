"""Full games with selective transformer decisions and exact trajectory reuse."""

from pathlib import Path
import argparse
import json
import time
import torch
import numpy as np

from jepa_features import digest
from jepa_match import play, Watch, CachedSearch
from jepa_pivotal_data import check
from jepa_reconsider import Reconsider, options, observe, predict, decide, load_models
from jepa_reconsider_panel import cpu, tasks, load
from jepa_report import interval
from jepa_turn import TurnPlanner
from jepa_worlds import read, save, Host, MODE, fingerprint, manifest

HERE = Path(__file__).resolve().parent
ARMS = ("original", "search", "jepa", "control")


class Strict:
    """Advance only the independent v115 game. Never simulate during verification."""

    def __init__(self, native):
        self.h = native
        self.start = True

    def ask(self, cmd, *args):
        if cmd == "start":
            return self.h.ask(cmd, *args)
        check(cmd in ("play", "finish"), "missing forecast for this exact prefix")
        step = "finish" if self.start else "play"
        self.start = False
        return self.h.ask(step, *args)


class Track:
    """Record every visible input at which two otherwise identical players may diverge."""

    def __init__(self, player):
        self.player = player
        self.probes, self.cost = player.probes, player.cost
        self.frames = []

    def done(self):
        return self.player.done()

    def decide(self, host, row, prev, index):
        n = len(self.probes)
        move = self.player.decide(host, row, prev, index)
        if len(self.probes) > n:
            p = self.probes[-1]
            check(
                len(self.probes) == n + 1
                and p["index"] == index
                and p["observation"] == fingerprint(row),
                "unmatched main probe",
            )
            moves = options(p)
            if moves:
                self.frames.append(
                    dict(index=index, view=observe(row), candidates=moves, chosen=move)
                )
            else:
                check(move == p["chosen"], "unrecorded decision")
        else:
            check(move == row["base"], "unrecorded override")
        return move


def compare(frames, arm, models):
    """A matching answer at every possible divergence implies the same game by induction."""
    votes = []
    for f in frames:
        obs, moves = f["view"], f["candidates"]
        scores = {}
        if arm in ("jepa", "control"):
            scores = predict(models[arm], obs, moves)
        else:
            check(arm == "search", "unknown method")
        selected = decide(moves, scores.get("scores"))
        answer = selected if selected is not None else obs["base"]
        if answer != f["chosen"]:
            return None
        votes.append(dict(index=f["index"], chosen=answer, **scores))
    return votes


def check_game(actual, expected):
    for k in ("seed", "seat", "prompts", "probes", "changes"):
        check(actual[k] == expected[k], "different game " + k)
    check(
        all(
            actual["end"].get(k) == expected["end"].get(k)
            for k in ("winner", "error", "turn", "life")
        ),
        "different final result",
    )


def play_once(a, main, arm, models, ref, seat, tag, verify):
    t = cpu()
    game = ref["game"]
    actor = {} if verify else dict(actor=a / "actor-segments")
    native = Host(game["file"], game["pair"], "115", MODE, **actor)
    try:
        cfg = main.cfg
        folder = (
            a / "cache" / cfg["actor_sha256"] / digest(a / "dev/settings.json") / tag
        )
        driver = CachedSearch(
            Strict(native) if verify else Watch(native, segments=True), folder
        )
        pilot = main.new(seat)
        if arm != "original":
            check(arm == "search" or arm in models, "missing pair model")
            pilot = Reconsider(pilot, models.get(arm))
        tracker = Track(pilot)
        d = play(driver, game["seed"], seat, tracker, ref)
        d.update(frames=tracker.frames, hits=driver.hits)
    finally:
        native.close()
    d["cpu"] = round(cpu() - t, 5)
    return d


def unique(a, main, arm, models, ref, seat, tag):
    if arm == "original":
        actual = read(a / "resources-segments" / (tag + ".json.gz"))
    else:
        actual = play_once(a, main, arm, models, ref, seat, tag, False)
    proof = play_once(a, main, arm, models, ref, seat, tag, True)
    check_game(proof, actual)
    if arm != "original":
        check(actual["frames"] == proof["frames"], "different decision evidence")
    frames = proof["frames"]
    votes = compare(frames, arm, models) if arm != "original" else []
    check(votes is not None, "inconsistent second opinion")
    return dict(
        game=proof, votes=votes, play_cpu=actual.get("cpu", 0), replay_cpu=proof["cpu"]
    )


def register(a):
    folder = a / "reconsider-duels"
    panel = a / "reconsider/settings.json"
    cfg = load(panel)
    for name, h in cfg["source"].items():
        check(digest(HERE / name) == h, "changed intervention policy")
    q, inputs = tasks(a)
    check(
        [r[0] for r in q] == cfg["cases"]
        and inputs == cfg["inputs"]
        and cfg["models"] == digest(a / "pivotal/settings.json")
        and cfg["dev"] == digest(a / "dev/settings.json")
        and cfg["resources"] == digest(a / "resources-segments/settings.json"),
        "changed development panel",
    )
    policy = load(a / "resources-segments/settings.json")["cfg"]
    check(
        policy["memo"]
        and policy["watch"]
        and policy["segments"]
        and policy["actor_sha256"] == digest(a / "actor-segments")
        and policy["position_sha256"] == digest(a / "position.pt"),
        "changed search",
    )
    manifest(
        folder,
        dict(
            panel=digest(panel),
            arms=list(ARMS),
            games=96,
            mode=MODE,
            primary="JEPA minus supervised outright wins against v115, in percentage points. All 48 development deals from both seats. Count draws and errors as non-wins. Paired 95% bootstrap over deals.",
            secondary="Compare each player against the original resources policy, and the pair models against taking the largest qualifying search gain. No training or tuning on the game outcomes.",
            reuse="Only when every decision eligible for a second opinion in a verified game has the exact same chosen action. Otherwise run a new game. The independent v115 actor reproduces each unique trajectory, replaying cached simulations only for matching prefixes.",
            source={f.name: digest(f) for f in sorted(HERE.glob("*.py"))},
        ),
    )
    return folder, policy


def report(rows, arms):
    check(
        [(r["deal"], r["seat"]) for r in rows]
        == [(i, s) for i in range(48) for s in (0, 1)],
        "incomplete blocks",
    )
    wins = {k: np.array([r[k]["win"] for r in rows]) for k in arms}

    def paired(left, right):
        d = wins[left] - wins[right]
        return dict(
            gained=int((d > 0).sum()),
            lost=int((d < 0).sum()),
            **interval(100 * d.reshape(48, 2).mean(1)),
        )

    contrasts = {
        k + "-" + base: paired(k, base)
        for k in arms
        for base in ("original", "search")
        if k != base and k != "original"
    }
    if "jepa" in arms:
        contrasts["jepa-control"] = paired("jepa", "control")
    return dict(
        games=len(rows),
        outcomes={
            k: dict(
                wins=int(v.sum()),
                errors=sum(r[k]["error"] for r in rows),
                **interval(100 * v.reshape(48, 2).mean(1)),
            )
            for k, v in wins.items()
        },
        contrasts=contrasts,
        rows=rows,
    )


def table(a, folder, main, arms, models, hashes):
    plan = digest(folder / "settings.json")
    rows = []
    for i in range(48):
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(
            ref["game"] == load(a / "dev/settings.json")["games"][i], "changed fixture"
        )
        for s in (0, 1):
            tag = f"{i:03}-{s}"
            records = {}
            row = dict(deal=i, seat=s, format=ref["game"]["format"])
            for arm in arms:
                f = folder / f"{tag}-{arm}.json.gz"
                attestation = folder / "proof" / (f.stem + ".json")
                identity = dict(plan=plan, arm=arm, model=hashes.get(arm), tag=tag)
                if not f.exists():
                    record = None
                    for owner, old in records.items():
                        votes = compare(old["frames"], arm, models)
                        if votes is not None:
                            record = dict(
                                reused=owner,
                                source=row[owner]["hash"],
                                votes=votes,
                                play_cpu=0,
                                replay_cpu=0,
                            )
                            break
                    if record is None:
                        record = unique(a, main, arm, models, ref, s, tag)
                    save(f, dict(identity=identity, **record))
                h = digest(f)
                r = read(f)
                check(r["identity"] == identity, "wrong player")
                owner = r.get("reused")
                if owner is None:
                    game = r["game"]
                    records[arm] = game
                    check(
                        game["seat"] == s and game["seed"] == ref["game"]["seed"],
                        "wrong game",
                    )
                    if arm == "original":
                        check_game(
                            game, read(a / "resources-segments" / (tag + ".json.gz"))
                        )
                else:
                    check(
                        owner in records and r["source"] == row[owner]["hash"],
                        "not an independently replayed game",
                    )
                    game = records[owner]
                if arm != "original":
                    votes = compare(game["frames"], arm, models)
                    check(
                        votes is not None and votes == r["votes"],
                        "different decisions on replay",
                    )
                if not attestation.exists():
                    tmp = attestation.with_suffix(".tmp")
                    tmp.write_text(json.dumps(dict(identity=identity, sha=h), indent=2))
                    tmp.replace(attestation)
                    print(
                        tag,
                        arm,
                        owner or "native",
                        game["prompts"],
                        len(game["frames"]),
                        r["play_cpu"],
                        r["replay_cpu"],
                        flush=True,
                    )
                check(
                    load(attestation) == dict(identity=identity, sha=h),
                    "changed evidence",
                )
                end = game["end"]
                row[arm] = dict(
                    hash=h,
                    proof=digest(attestation),
                    reused=owner,
                    error="error" in end,
                    win=int("error" not in end and end.get("winner") == s),
                    changes=len(game["changes"]),
                    frames=len(game["frames"]),
                    proposals=sum(
                        f["chosen"] != f["view"]["base"] for f in game["frames"]
                    ),
                )
            rows.append(row)
    return dict(plan=plan, models=hashes, **report(rows, arms))


def run(a, register_only=False, follow=False):
    torch.set_num_threads(1)
    folder = a / "reconsider-duels"
    check(register_only or (folder / "settings.json").exists(), "register first")
    folder, cfg = register(a)
    print(digest(folder / "settings.json"), flush=True)
    if register_only:
        return
    (folder / "proof").mkdir(exist_ok=True)
    main = TurnPlanner(a, cfg)
    baseline = table(a, folder, main, ARMS[:2], {}, {})
    manifest(folder / "baseline", baseline)
    print("Initial comparison", baseline["contrasts"], flush=True)
    while not (a / "pivotal/complete/settings.json").exists():
        if not follow:
            return
        time.sleep(60)
    models, hashes = load_models(a, True)
    manifest(
        folder / "weights",
        dict(complete=digest(a / "pivotal/complete/settings.json"), models=hashes),
    )
    result = table(a, folder, main, ARMS, models, hashes)
    check(
        result["contrasts"]["search-original"]
        == baseline["contrasts"]["search-original"],
        "control drift",
    )
    manifest(folder / "report", result)
    print(result["outcomes"], result["contrasts"], flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--register-only", action="store_true")
    parser.add_argument("--follow", action="store_true")
    args = parser.parse_args()
    run(args.root, args.register_only, args.follow)
