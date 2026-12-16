"""Replay one mode change at common v115 prefixes, then follow v115 to the outcome."""

import json, sys, hashlib
from collections import Counter
from pathlib import Path
import numpy as np
import torch
from jepa_frontier import check, load
from jepa_features import digest
from jepa_worlds import manifest, read, save, Host, MODE, check_root, fingerprint
from jepa_trick_coverage import visible
from jepa_cost_choices import setup, ordered, candidate, SEED
from jepa_wide_duels import cpu

HERE = Path(__file__).resolve().parent


def register(a):
    folder, tasks, ids, allowed = setup(a)
    src = folder / "cases/settings.json"
    d = load(src)
    cases = d["selected"]
    check(
        d["plan"] == digest(folder / "settings.json")
        and cases == ordered(d["cases"])
        and len(cases) == 44
        and len(d["cases"]) == 156,
        "wrong schedule",
    )
    check(
        len(set((c["seat"], c["seed"], c["card"]) for c in cases)) == len(cases)
        and all(c["base"] == 0 and c["alt"] == 1 for c in cases),
        "two-option comparison",
    )
    for c in cases:
        j = tasks[c["job"]]
        check(
            j["pair"] == c["pair"]
            and j["seeds"][c["position"]] == c["seed"]
            and c["pair"][c["seat"] ^ (c["seed"] & 1)] in allowed,
            "wrong deal",
        )
    out = a / "cost-replay"
    manifest(
        out,
        dict(
            cases=digest(src),
            source=d["plan"],
            code={
                f: digest(HERE / f)
                for f in ("jepa_cost_replay.py", "test_jepa_cost_replay.py")
            },
            primary="Compare a decrease in the count of the selected card at the next same-turn priority prompt of the same player. Use the paired subset with a recorded next prompt in both branches. Count missing pairs and life differences separately.",
            secondary="Exploratory outright wins under one changed option with v115 continuing. Pair all 44 interventions, bootstrap unordered training matchups 10000 times. Errors count zero. This is a diagnostic on selected moves, not a full-game policy estimate.",
            audit="Validate the v115 prefix up to each option, reproduce the teacher game and alternate trajectory independently on the first case per card and on all changes in win credit. Always retain the original actor and model.",
        ),
    )
    return out, cases, ids


def take(r):
    return {k: r[k] for k in ("x", "actor", "base", "turn", "ask", "life")}


def after(row, c, before):
    if row is None:
        return None
    check(
        row["actor"] == c["seat"]
        and row["turn"] == c["turn"]
        and row["ask"] == "Priority",
        "wrong followup",
    )
    v = visible(row)
    n = v["hand"][c["card"]]
    return dict(
        copies=n,
        fewer=n < c["copies"],
        on_stack=v["stack"][c["card"]],
        life=row["life"][c["seat"]],
        delta=row["life"][c["seat"]] - before,
        phase=v["phase"],
        fingerprint=fingerprint(row),
    )


def observe(seq, c):
    return next(
        (
            r
            for r in seq
            if r["actor"] == c["seat"]
            and r["turn"] == c["turn"]
            and r["ask"] == "Priority"
        ),
        None,
    )


def summarize(c, rows, end):
    before = rows[c["index"] - 1]["life"][c["seat"]]
    witness = observe(rows[c["index"] + 1 :], c)
    return dict(
        before=before,
        next=after(witness, c, before),
        prompts=len(rows),
        trace=hashlib.sha256(
            json.dumps(rows, separators=(",", ":"), sort_keys=True).encode()
        ).hexdigest(),
        end={k: end[k] for k in ("winner", "error", "turn", "life") if k in end},
    )


def play(c, teacher, alternate):
    h = Host("train.json", c["pair"], "115", MODE)
    rows = []
    try:
        r = h.ask("start", c["seed"], 2)
        while "x" in r:
            j = len(rows)
            if j >= 1800:
                r = dict(error="prompt cap")
                break
            if j <= c["index"] or not alternate:
                check_root(teacher["rows"][j], r)
            row = take(r)
            rows.append(row)
            move = row["base"]
            if j == c["index"]:
                check(
                    row["actor"] == c["seat"]
                    and row["ask"] == "ChooseModes"
                    and fingerprint(row) == c["mode"]
                    and move == c["base"]
                    and bytes.fromhex(row["x"])[4] == 2,
                    "invalid mode",
                )
                if alternate:
                    move = c["alt"]
            r = h.ask("play" if j else "finish", move)
    finally:
        h.close()
    check(len(rows) > c["index"] and (("winner" in r) != ("error" in r)), "no outcome")
    return summarize(c, rows, r)


def win(c, d):
    return int("error" not in d["end"] and d["end"].get("winner") == c["seat"])


def reference(a, c, ids):
    tr = read(a / f"card-games-0/{c['job']:04}.json.gz")[c["position"]]
    check(
        tr["seed"] == c["seed"] and tr["pair"] == c["pair"] and "winner" in tr["end"],
        "not the original",
    )
    q = candidate(tr["rows"], c["index"] - 1, c["seat"], ids)
    check(q and all(c[k] == v for k, v in q.items()), "wrong offer")
    return tr, summarize(c, list(map(take, tr["rows"])), tr["end"])


def case(a, c, plan, first, ids):
    start = cpu()
    tr, t = reference(a, c, ids)
    alt = play(c, tr, True)
    check(t["before"] == alt["before"], "different life")
    repeat = first or win(c, t) != win(c, alt)
    if repeat:
        check(play(c, tr, False) == t, "teacher replay mismatch")
        check(play(c, tr, True) == alt, "alternate replay mismatch")
    return dict(
        plan=plan, case=c, original=t, alternate=alt, replayed=repeat, cpu=cpu() - start
    )


def metrics(rows):
    both = [r for r in rows if r["original"]["next"] and r["alternate"]["next"]]
    pairs = Counter()
    for r in both:
        t, x = (r[k]["next"]["fewer"] for k in ("original", "alternate"))
        pairs[
            "both" if t and x else "original" if t else "alternate" if x else "neither"
        ] += 1
    delta = np.array(
        [win(r["case"], r["alternate"]) - win(r["case"], r["original"]) for r in rows]
    )
    return dict(
        interventions=len(rows),
        matched=len(both),
        observed={
            k: sum(r[k]["next"] is not None for r in rows)
            for k in ("original", "alternate")
        },
        fewer=dict(pairs),
        life_difference=dict(
            Counter(
                str(r["alternate"]["next"]["life"] - r["original"]["next"]["life"])
                for r in both
            )
        ),
        wins={
            k: sum(win(r["case"], r[k]) for r in rows)
            for k in ("original", "alternate")
        },
        errors={
            k: sum("error" in r[k]["end"] for r in rows)
            for k in ("original", "alternate")
        },
        gained=int((delta > 0).sum()),
        lost=int((delta < 0).sum()),
    )


def run(a):
    torch.set_num_threads(1)
    out, cases, ids = register(a)
    plan = digest(out / "settings.json")
    print("registered", plan, len(cases), flush=True)
    seen = set()
    hashes = {}
    rows = []
    for i, c in enumerate(cases):
        path = out / f"{i:03}.json.gz"
        initial = c["card"] not in seen
        if not path.exists():
            save(path, case(a, c, plan, initial, ids))
        d = read(path)
        check(
            d["plan"] == plan
            and d["case"] == c
            and d["original"] == reference(a, c, ids)[1],
            "wrong record",
        )
        check(
            d["replayed"]
            == (initial or win(c, d["original"]) != win(c, d["alternate"])),
            "missing replay",
        )
        seen.add(c["card"])
        hashes[path.name] = digest(path)
        rows.append(d)
        print("case", i + 1, round(d["cpu"], 3), flush=True)
    check(len(rows) == len(hashes) == 44 and register(a)[1] == cases, "incomplete run")
    names = [""] + load(Path("names.json"))
    y = np.array(
        [
            win(c, d["alternate"]) - win(c, d["original"])
            for c, d in zip(cases, rows, strict=True)
        ]
    )
    _, g = np.unique([c["job"] for c in cases], return_inverse=True)
    n = np.bincount(g)
    totals = np.bincount(g, weights=y)
    boot = np.random.default_rng(SEED).integers(len(n), size=(10000, len(n)))
    gains = totals[boot].sum(1) / n[boot].sum(1)
    report = dict(
        plan=plan,
        files=hashes,
        summary=metrics(rows),
        by_card={
            names[k]: metrics([r for r in rows if r["case"]["card"] == k])
            for k in sorted(seen)
        },
        matchups=len(n),
        mean=float(y.mean()),
        interval95=np.quantile(gains, [0.025, 0.975]).tolist(),
        cpu=sum(r["cpu"] for r in rows),
        replays=sum(2 * r["replayed"] for r in rows),
    )
    out_file = out / "result.json"
    if out_file.exists():
        check(load(out_file) == report, "changed report")
    else:
        out_file.write_text(json.dumps(report, indent=2) + "\n")
    print(report["summary"])


if __name__ == "__main__":
    run(Path(sys.argv[1]))
