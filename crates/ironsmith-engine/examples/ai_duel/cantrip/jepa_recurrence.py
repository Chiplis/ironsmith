"""How often does v115 select a skipped play again in the same turn?"""

from pathlib import Path
import sys, json
from collections import Counter
from functools import lru_cache
import numpy as np
from jepa_worlds import manifest, save, fingerprint
from jepa_frontier import load, digest, check
from jepa_features import unpack, CAST, PASS, STACK
from jepa_deltas import jobs, check_game, menu
from jepa_card_data import outcome
from network import model

HERE = Path(__file__).resolve().parent
N = 38
FIT = 24
ACTIVATE = model.LAYOUT["actions"].index("ActivateAbility") + 1


@lru_cache(maxsize=256)
def actions(x):
    raw = bytes.fromhex(x)
    d = unpack([raw])
    kind, c, p, ids = [d[k][0] for k in ("kind", "cats", "ptrs", "card")]
    reply = bool(((kind == 3) & (c[:, 0] == STACK) & (c[:, 2] == 2)).any())
    result = []
    for i in range(raw[3], raw[3] + raw[4]):
        j = int(p[i, 0])
        token, action = c[i, 7:9]
        group = (
            "pass"
            if token == PASS
            else {CAST: "cast", ACTIVATE: "activate", 1: "land"}.get(action, "misc")
        )
        result.append((group, int(ids[j]) if j != 255 else 0))
    return tuple(result), int(c[0, 3]), reply


def priority(r):
    check(
        r["ask"] == "Priority"
        and not set(r)
        & {"seed", "winner", "label", "outcome", "end", "sampled_opponent"},
        "expected visible priority",
    )
    width = menu(r)
    opts, phase, reply = actions(r["x"])
    check(width == len(opts), "short menu")
    return opts, phase, reply


def retry(branch, old):
    r = branch["rows"][0]
    if old[0] not in ("cast", "activate", "land") or not old[1]:
        return None
    for i, m in enumerate(branch["rows"][1:], 1):
        if m["turn"] != r["turn"]:
            break
        if m["actor"] != r["actor"] or m["ask"] != "Priority":
            continue
        opts, phase, reply = priority(m)
        if opts[m["base"]] == old:
            return dict(
                offset=i,
                phase=phase,
                reply=reply,
                can_pass=("pass", 0) in opts,
                observation=fingerprint(m),
            )
    return None


def facts(game, branch, j):
    """Teacher and rival interventions stay in the order of the path archive."""
    seat, t = branch["seat"], branch["turn"]
    r = branch["rows"][0]
    old = new = (r["ask"], 0)
    again = None
    phase = None
    reply = None
    if r["ask"] == "Priority":
        opts, phase, reply = priority(r)
        old, new = opts[branch["base"]], opts[branch["other"]]
        again = retry(branch, old)
    pair = [
        next((b["x"] for b in l["turns"] if b["turn"] == t + 1), None)
        for l in (game, branch)
    ]
    same = pair[0] == pair[1] if None not in pair else None
    root_index = sum(m["turn"] < t for m in game["rows"]) + branch["index"]
    check(game["rows"][root_index] == r, "changed teacher root")
    return dict(
        job=j,
        seed=game["seed"],
        seat=seat,
        turn=t,
        index=root_index,
        observation=fingerprint(r),
        old=old[0],
        new=new[0],
        card=old[1],
        duplicate=old == new and bool(old[1]),
        base=r["base"],
        other=branch["other"],
        phase=phase,
        reply=reply,
        retry=again,
        same=same,
        original=game["end"]["winner"],
        alternative=branch["end"]["winner"],
    )


def stats(rows):
    changed = [r for r in rows if r["original"] != r["alternative"]]
    return dict(
        pairs=len(rows),
        deals=len({r["seed"] for r in rows}),
        retry=sum(r["retry"] is not None for r in rows),
        both_next=sum(r["same"] is not None for r in rows),
        same=sum(r["same"] is True for r in rows),
        same_changed=sum(r["same"] is True for r in changed),
        changed=len(changed),
        gains=sum(r["alternative"] == r["seat"] for r in changed),
        lost=sum(r["original"] == r["seat"] for r in changed),
    )


def eligible(r):
    return r["old"] in ("cast", "activate") and r["new"] == "pass" and r["card"] > 0


def candidate(r):
    a = r["retry"]
    return bool(
        eligible(r) and not r["reply"] and a and a["can_pass"] and not a["reply"]
    )


def summary(rows):
    pool = [r for r in rows if eligible(r)]
    return dict(
        all=stats(rows),
        priority=stats([r for r in rows if r["phase"] is not None]),
        deferred=stats(pool),
        repeat=stats([r for r in pool if r["retry"]]),
        no_repeat=stats([r for r in pool if not r["retry"]]),
        possible=stats([r for r in rows if candidate(r)]),
        same_phase=stats(
            [r for r in rows if candidate(r) and r["phase"] == r["retry"]["phase"]]
        ),
        categories={
            k: stats([r for r in rows if r["old"] == k and not r["duplicate"]])
            for k in ("cast", "activate", "land", "pass")
        },
    )


def extract(a, part, expected, schedule):
    j = part
    src = a / "card-data-0" / f"{j:03}.npz"
    check(digest(src) == expected, "wrong training data")
    with np.load(src, allow_pickle=False) as z:
        hashes = json.loads(str(z["meta"]))["hashes"]
    rows = []
    for k, h in zip(range(8 * j, 8 * j + 8), hashes, strict=True):
        f = a / "card-games-0" / f"{k:04}.json.gz"
        check(digest(f) == h, "wrong traces")
        job = schedule[k]
        for g, seed in zip(load(f), job["seeds"], strict=True):
            check_game(g, job, seed)
            rows.extend(facts(g, b, k) for b in g["branches"] if "winner" in b["end"])
    return rows


def validate(rows, path, part):
    check(digest(path) == part["sha"] and len(rows) == part["count"], "changed paths")
    with np.load(path, allow_pickle=False) as v:
        for k in ("deal", "turn", "seat"):
            check(
                np.array_equal(v[k], [r["seed" if k == "deal" else k] for r in rows]),
                "misaligned rows",
            )
        check(
            np.array_equal(
                v["y"],
                [
                    [
                        outcome(dict(winner=r[k]), r["seat"])
                        for k in ("original", "alternative")
                    ]
                    for r in rows
                ],
            ),
            "misaligned outcomes",
        )


def run(a, register):
    panel = load(a / "paths-38/settings.json")
    report = load(a / "long-paths/result.json")
    check(
        len(report["parts"]) == len(panel["shards"]) == N and panel["split"] == FIT,
        "wrong training panel",
    )
    out = a / "recurrence"
    plan = out / "settings.json"
    check(register or plan.exists(), "register first")
    manifest(
        out,
        dict(
            source={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
            shards=panel["shards"],
            fit=FIT,
            primary="Measure how often a cast or activation replaced by passing is selected again by v115 within that turn. Compare winner changes and exact next-boundary observations across both seats. Match action family and card name, excluding unknown names.",
            candidate="For a second intervention require no opposing stack at either decision and a legal pass. No selection on original or alternative outcome. Analyze fitting and exploratory training check panels separately.",
            checks=digest(a / "long-paths/result.json"),
            inputs=digest(a / "paths-38/settings.json"),
        ),
    )
    key = digest(plan)
    if register:
        print("Registered", key)
        return
    schedule = jobs(0)
    files = {}
    panels = {"fit": [], "check": []}
    for j, h in enumerate(panel["shards"]):
        dest = out / f"{j:03}.json.gz"
        if not dest.exists():
            rows = extract(a, j, h, schedule)
            validate(rows, a / "long-paths" / f"{j:03}.npz", report["parts"][j])
            save(dest, dict(rows=rows, plan=key, shard=j))
        raw = load(dest)
        check(raw["plan"] == key and raw["shard"] == j, "wrong cache")
        validate(raw["rows"], a / "long-paths" / f"{j:03}.npz", report["parts"][j])
        files[dest.name] = digest(dest)
        panels["fit" if j < FIT else "check"].extend(raw["rows"])
        print(j, len(raw["rows"]), flush=True)
    totals = {k: summary(rows) for k, rows in panels.items()}
    check(sum(v["all"]["pairs"] for v in totals.values()) == 6603, "missing decisions")
    result = dict(plan=key, files=files, summary=totals)
    dst = out / "result.json"
    if dst.exists():
        check(load(dst) == result, "inconsistent result")
    else:
        tmp = dst.with_suffix(".tmp")
        tmp.write_text(json.dumps(result, indent=2) + "\n")
        tmp.replace(dst)
    for k, v in totals.items():
        print(k, v["deferred"], v["repeat"], v["possible"])


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
