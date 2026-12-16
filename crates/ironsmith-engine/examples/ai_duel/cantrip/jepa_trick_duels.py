"""Paired end-to-end comparisons of a public combat policy and shorter prefixes."""

from pathlib import Path
from collections import Counter
import argparse, json, random
import numpy as np
import torch
from jepa_trick_training import select
from jepa_trick_line import choose, event, first
from jepa_features import digest
from jepa_frontier import check, load
from jepa_worlds import Host, MODE, read, save, manifest, check_root, fingerprint
from jepa_wide_duels import cpu

HERE = Path(__file__).resolve().parent
ARMS = ("game", "turn", "once")
SEED = 261219
LIMIT = 32


def register(a):
    folder, tasks, decks = select(a)
    src = folder / "cases/settings.json"
    parsed = load(src)
    cases = parsed["cases"]
    check(
        parsed["source"] == digest(folder / "settings.json")
        and len(cases) == 79
        and len(set((c["seed"], c["seat"]) for c in cases)) == 79,
        "different trigger set",
    )
    for c in cases:
        j = tasks[c["job"]]
        check(
            j["pair"] == c["pair"]
            and j["seeds"][c["position"]] == c["seed"]
            and j["format"] == c["format"]
            and c["deck"] == c["pair"][c["seat"] ^ (c["seed"] & 1)]
            and c["deck"] in decks
            and c["first"]["seat"] == c["seat"],
            "other teacher deal",
        )
    cases = sorted(cases, key=lambda c: (c["seed"], c["seat"]))
    random.Random(SEED).shuffle(cases)
    out = a / "trick-duels"
    manifest(
        out,
        dict(
            cases=digest(src),
            settings=parsed["source"],
            code={
                k: digest(HERE / k)
                for k in ("jepa_trick_duels.py", "test_jepa_trick_duels.py")
            },
            arms=list(ARMS),
            order=[[c["seed"], c["seat"]] for c in cases],
            seed=SEED,
            limit=LIMIT,
            primary="Whole-game timing policy minus one override on 79 triggered training seats. Endpoints are outright wins, failures and draws count zero. Resample 28 unordered matchups as blocks, 10000 trials.",
            secondary="Through the first turn versus one change, whole game versus through the first turn and whole game versus v115. Also report gains, losses, distinct deals, number and types of changes, repeat decisions and combined CPU.",
            verification="Match the archived v115 prefix to the first departure, verify every stored public decision by recomputation, then force the recorded choices through the original actor in a new process on the first case and every case with an outcome change. Reuse a trajectory only with an identical sequence of moves.",
            scope="Training only. Decks were screened for qualifying tricks and these seats had a first opportunity. There is no independent strength estimate. No search or learned weights enter these plays.",
        ),
    )
    return out, cases


def available(arm, changes, turn):
    check(arm in ARMS, "unknown policy")
    return len(changes) < LIMIT and (
        not changes or arm == "game" or (arm == "turn" and changes[0]["turn"] == turn)
    )


def decision(arm, changes, row, i):
    if not available(arm, changes, row["turn"]):
        return None
    proposed = choose(row, bool(changes))
    if proposed is None:
        return None
    d = event(row, i, proposed)
    if d["rule"] in ("boost", "attack", "focus", "deploy") and any(
        x["observation"] == d["observation"] and x["turn"] == d["turn"] for x in changes
    ):
        return None
    return d


def public_row(row):
    check("truth" not in row and not row.get("node", 0), "private information")
    return {k: row[k] for k in ("actor", "turn", "ask", "x", "base")}


def trajectory(c, teacher, arm, forced=None):
    h = Host("train.json", c["pair"], "115", MODE)
    actions = []
    prompts = []
    i = 0
    try:
        r = h.ask("start", c["seed"], 2)
        while "x" in r:
            if i >= 1800:
                r = dict(error="prompt cap")
                break
            if not actions:
                check_root(teacher["rows"][i], r)
            row = public_row(r)
            move = row["base"]
            if row["actor"] == c["seat"]:
                if forced is None:
                    delta = decision(arm, actions, row, i)
                else:
                    k = len(actions)
                    delta = (
                        forced[k]
                        if k < len(forced) and forced[k]["index"] == i
                        else None
                    )
                if delta is not None:
                    check(
                        (
                            delta["base"],
                            delta["turn"],
                            delta["seat"],
                            delta["observation"],
                            delta["ask"],
                        )
                        == (move, row["turn"], c["seat"], fingerprint(row), row["ask"]),
                        "bad observation",
                    )
                    if not actions:
                        check(delta == c["first"], "first change differs")
                    actions.append(delta)
                    move = delta["choice"]
                if row["ask"] in ("Priority", "ChooseTarget", "DeclareAttackers"):
                    prompts.append(dict(index=i, **row))
            check(0 <= move < bytes.fromhex(row["x"])[4], "illegal choice")
            r = h.ask("play" if i else "finish", move)
            i += 1
    finally:
        h.close()
    check(
        actions
        and (forced is None or actions == forced)
        and (("winner" in r) != ("error" in r)),
        "incomplete path",
    )
    return dict(changes=actions, end=r, prompts=i, own=prompts)


def audit(c, record, arm):
    actions = []
    last = -1
    for row in record["own"]:
        i = row["index"]
        check(
            row["actor"] == c["seat"]
            and last < i < record["prompts"]
            and set(row) == {"index", "actor", "ask", "base", "x", "turn"},
            "wrong action log",
        )
        d = decision(arm, actions, public_row(row), i)
        if d is not None:
            actions.append(d)
        last = i
    check(
        actions and actions[0] == c["first"] and actions == record["changes"],
        "different choices",
    )
    return actions


def prefix(arm, changes):
    expected = []
    for d in changes:
        if not available(arm, expected, d["turn"]):
            break
        expected.append(d)
    return expected


def verify_paths(c, d):
    check(
        set(d["use"]) == set(ARMS) and set(d["use"].values()) == set(d["runs"]),
        "missing trajectory",
    )
    top = d["runs"]["game"]
    for arm in ARMS:
        r = d["runs"][d["use"][arm]]
        check(audit(c, r, arm) == prefix(arm, top["changes"]), "wrong stopping point")
    check(
        len(d["runs"])
        == len({tuple(i["index"] for i in r["changes"]) for r in d["runs"].values()}),
        "duplicate simulation",
    )


def win(c, g):
    return int(g["end"].get("winner") == c["seat"] and "error" not in g["end"])


def required(i, c, d):
    all_runs = dict(d["runs"], teacher=d["teacher"])
    return (
        sorted(all_runs)
        if not i or len(set(win(c, r) for r in all_runs.values())) > 1
        else []
    )


def run_case(a, i, c, plan):
    start = cpu()
    t = read(a / "card-games-0" / f"{c['job']:04}.json.gz")[c["position"]]
    check(
        t["seed"] == c["seed"]
        and t["pair"] == c["pair"]
        and first(t["rows"], c["seat"]) == c["first"]
        and "winner" in t["end"],
        "changed teacher",
    )
    d = dict(plan=plan, case=c, teacher=dict(end=t["end"]), runs={}, use={})
    for arm in ARMS:
        if d["runs"]:
            requested = prefix(arm, d["runs"]["game"]["changes"])
            k = next(
                (k for k, v in d["runs"].items() if v["changes"] == requested), None
            )
            if k is not None:
                d["use"][arm] = k
                continue
        d["runs"][arm] = trajectory(c, t, arm)
        d["use"][arm] = arm
    verify_paths(c, d)
    repeats = []
    for k in required(i, c, d):
        if k == "teacher":
            replay_teacher(c, t)
        else:
            r = d["runs"][k]
            check(trajectory(c, t, k, r["changes"]) == r, "native replay changed")
        repeats.append(k)
    return dict(d, verified=repeats, seconds=cpu() - start)


def replay_teacher(c, t):
    h = Host("train.json", c["pair"], "115", MODE)
    try:
        r = h.ask("start", c["seed"], 2)
        for i, q in enumerate(t["rows"]):
            check_root(q, r)
            r = h.ask("play" if i else "finish", r["base"])
        check(
            all(
                r.get(k) == t["end"].get(k) for k in ("winner", "turn", "life", "error")
            ),
            "teacher outcome changed",
        )
    finally:
        h.close()


def compare(delta, go, seed):
    _, ids = np.unique(go, return_inverse=True)
    sizes = np.bincount(ids)
    sums = np.bincount(ids, weights=delta)
    b = np.random.default_rng(seed).integers(len(sizes), size=(10000, len(sizes)))
    boot = sums[b].sum(1) / sizes[b].sum(1)
    return dict(
        gained=int((delta > 0).sum()),
        lost=int((delta < 0).sum()),
        net=int(delta.sum()),
        mean=float(delta.mean()),
        interval95=np.quantile(boot, [0.025, 0.975]).tolist(),
    )


def report(cases, rows, plan, hashes):
    check(
        len(rows) == len(cases) == len(hashes) == 79
        and len(set(c["job"] for c in cases)) == 28,
        "no partial result",
    )
    wins = {k: [] for k in (*ARMS, "teacher")}
    edits = Counter()
    count = Counter()
    errors = Counter()
    repeats = 0
    for i, (c, d) in enumerate(zip(cases, rows, strict=True)):
        check(
            d["case"] == c and d["plan"] == plan and d["verified"] == required(i, c, d),
            "different experiment",
        )
        verify_paths(c, d)
        repeats += len(d["verified"])
        wins["teacher"].append(win(c, d["teacher"]))
        for k in ARMS:
            g = d["runs"][d["use"][k]]
            wins[k].append(win(c, g))
            errors[k] += int("error" in g["end"])
            count[k] += len(g["changes"])
        edits.update(x["rule"] for x in d["runs"]["game"]["changes"])
    w = {k: np.array(v) for k, v in wins.items()}
    group = [c["job"] for c in cases]
    seeds = np.array([c["seed"] for c in cases])

    def compare_arms(k, v):
        diff = w[k] - w[v]
        return dict(
            **compare(diff, group, SEED),
            distinct_gained=len(set(seeds[diff > 0])),
            distinct_lost=len(set(seeds[diff < 0])),
        )

    return dict(
        plan=plan,
        files=hashes,
        cases=len(rows),
        matchups=len(set(group)),
        deals=len(set(seeds)),
        wins={k: sum(v) for k, v in wins.items()},
        errors=dict(errors),
        changes=dict(count),
        rules=dict(edits),
        primary=compare_arms("game", "once"),
        secondary={
            "turn_vs_once": compare_arms("turn", "once"),
            "game_vs_turn": compare_arms("game", "turn"),
            "game_vs_teacher": compare_arms("game", "teacher"),
        },
        by_deck={
            str(k): {
                arm: int(v[[c["deck"] == k for c in cases]].sum())
                for arm, v in w.items()
            }
            for k in sorted(set(c["deck"] for c in cases))
        },
        repeats=repeats,
        simulated=sum(len(d["runs"]) for d in rows),
        cpu_seconds=sum(d["seconds"] for d in rows),
        scope="Conditional on a first qualifying decision in the training set. No held-out playing strength estimate.",
    )


def run(a, register_only, limit):
    torch.set_num_threads(1)
    out, cases = register(a)
    plan = digest(out / "settings.json")
    print("registered", plan, len(cases), flush=True)
    if register_only:
        return
    results = []
    hashes = {}
    for i, c in enumerate(cases):
        path = out / f"{i:03}.json.gz"
        if not path.exists():
            record = run_case(a, i, c, plan)
            save(path, record)
        d = read(path)
        check(
            d["case"] == c and d["plan"] == plan and d["verified"] == required(i, c, d),
            "mismatched case",
        )
        verify_paths(c, d)
        hashes[path.name] = digest(path)
        results.append(d)
        print("case", i + 1, len(d["runs"]), round(d["seconds"], 2), flush=True)
        if limit and len(results) == limit and limit < len(cases):
            return
    check(register(a)[1] == cases, "schedule changed")
    r = report(cases, results, plan, hashes)
    p = out / "result.json"
    if p.exists():
        check(load(p) == r, "result changed")
    else:
        p.write_text(json.dumps(r, indent=2) + "\n")
    print(r["primary"], r["wins"])


if __name__ == "__main__":
    args = argparse.ArgumentParser()
    args.add_argument("root", type=Path)
    args.add_argument("--limit", type=int, default=0)
    args.add_argument("--register-only", action="store_true")
    opt = args.parse_args()
    run(opt.root, opt.register_only, opt.limit)
