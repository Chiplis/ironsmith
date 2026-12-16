"""Compare a full timing rule with a single pass on counterfactual training games."""

from pathlib import Path
import json, sys, random
import numpy as np
from jepa_recurrence import candidate
from jepa_frontier import load, digest, check
from jepa_hold import Hold, instant
from jepa_worlds import Host, MODE, save, manifest, fingerprint
from jepa_deltas import jobs
from jepa_wide_duels import cpu

HERE = Path(__file__).resolve().parent
SEED = 473081


def valid(r, texts):
    return bool(
        candidate(r)
        and r["old"] == "cast"
        and instant(texts[r["card"]])
        and all(
            phase not in (6, 7) and phase < 11
            for phase in (r["phase"], r["retry"]["phase"])
        )
    )


def isolate(r, pair):
    keys = (
        "job",
        "seed",
        "seat",
        "index",
        "turn",
        "observation",
        "base",
        "other",
        "card",
    )
    return dict(
        {k: r[k] for k in keys},
        pair=pair,
        offset=r["retry"]["offset"],
        second=r["retry"]["observation"],
    )


def register(a, register_only):
    source = a / "recurrence"
    out = a / "hold"
    check(register_only or (out / "settings.json").exists(), "register first")
    cfg = load(source / "settings.json")
    result = load(source / "result.json")
    check(
        result["plan"] == digest(source / "settings.json")
        and cfg["fit"] == 24
        and len(result["files"]) == 38,
        "wrong recurrence study",
    )
    check(
        cfg["source"]["jepa_recurrence.py"] == digest(HERE / "jepa_recurrence.py"),
        "different recurrence code",
    )
    names = ["unknown"] + load(Path("names.json"))
    info = load(Path("texts.json"))
    texts = [info.get(n, "") for n in names]
    schedule = jobs(0)
    cases = []
    results = {}
    for shard in range(24, 38):
        f = source / f"{shard:03}.json.gz"
        check(digest(f) == result["files"][f.name], "changed archive")
        raw = load(f)
        check(raw["plan"] == result["plan"] and raw["shard"] == shard, "wrong trace")
        for r in raw["rows"]:
            if not valid(r, texts):
                continue
            j = r["job"]
            job = schedule[j]
            check(j // 8 == shard and r["seed"] in job["seeds"], "changed deal")
            key = (r["seed"], r["index"])
            check(key not in results, "duplicate")
            cases.append(isolate(r, job["pair"]))
            results[key] = (r["original"], r["alternative"])
    random.Random(SEED).shuffle(cases)
    spec = dict(
        source={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
        files={
            n: digest(Path(n))
            for n in ("actor", "v115.json", "train.json", "texts.json", "names.json")
        },
        study=digest(source / "result.json"),
        cases=cases,
        bootstrap=10000,
        seed=SEED,
        selection="All eligible instant deferrals in exploratory training shards 24 through 37 with a first same-turn retry of the same card name, no opposing stack, a pass option and neither prompt at combat declaration or end step. No outcome selection.",
        primary="Difference in outright wins per intervention between the timing rule and a single pass. Count incomplete games as non-wins. Resample unordered matchups. Replay all changes of outcome plus the first case.",
        policy="Pass on the named instant until attackers or blockers, a reply to the opponent, or the opponent's end step. Return to v115 when the named card is used or the commitment expires after the opponent's turn. Replan on visible menus.",
        scope="Conditional timing comparison. Earlier records determine eligibility offline. No future observation or label is a feature of the rule. No full-game strength or per-arm computational efficiency estimate.",
    )
    check(cases, "empty experiment")
    manifest(out, spec)
    return out, digest(out / "settings.json"), texts, cases, results


def play(h, c, texts, forced=None):
    row = h.ask("start", c["seed"], 2)
    plan = None
    changes = []
    i = 0
    while "x" in row:
        if i >= 1800:
            row = dict(error="prompt cap")
            break
        b = row["base"]
        pick = b
        if forced is not None:
            if len(changes) < len(forced) and i == forced[len(changes)]["index"]:
                pick = forced[len(changes)]["choice"]
        elif i == c["index"]:
            check(
                row["actor"] == c["seat"]
                and row["turn"] == c["turn"]
                and fingerprint(row) == c["observation"]
                and b == c["base"],
                "missing exact fork",
            )
            plan, pick = Hold.begin(row, texts)
            check(plan.card == c["card"] and pick == c["other"], "missing first pass")
        elif plan is not None and row["actor"] == c["seat"]:
            pick, plan = plan.choose(row)
        if pick != b:
            check(
                row["actor"] == c["seat"] and 0 <= pick < bytes.fromhex(row["x"])[4],
                "invalid action",
            )
            changes.append(
                dict(
                    index=i,
                    turn=row["turn"],
                    observation=fingerprint(row),
                    base=b,
                    choice=pick,
                )
            )
        row = h.ask("play" if i else "finish", pick)
        i += 1
    check(
        len(changes) >= 2
        and changes[1]["index"] == c["index"] + c["offset"]
        and changes[1]["observation"] == c["second"],
        "did not reproduce the retry",
    )
    check(forced is None or changes == forced, "replay differed")
    check("winner" in row or "error" in row, "unknown result")
    return dict(changes=changes, end=row, prompts=i)


def simulate(c, texts, forced=None):
    h = Host("train.json", c["pair"], "115", MODE)
    try:
        return play(h, c, texts, forced)
    finally:
        h.close()


def summarize(cases, ends, results):
    check(len(cases) == len(ends) and cases, "incomplete timing panel")
    groups = {}
    wins = []
    deals = set()
    rescued = set()
    hurt = set()
    for c, end in zip(cases, ends, strict=True):
        refs = results[c["seed"], c["index"]]
        outcomes = [int(x == c["seat"]) for x in refs] + [
            int("error" not in end and end["winner"] == c["seat"])
        ]
        group = tuple(sorted(c["pair"]))
        groups.setdefault(group, []).append(outcomes[2] - outcomes[1])
        wins.append(outcomes)
        deals.add(c["seed"])
        if outcomes[2] > outcomes[1]:
            rescued.add(c["seed"])
        if outcomes[2] < outcomes[1]:
            hurt.add(c["seed"])
    teacher, single, hold = np.asarray(wins).T
    totals = np.array([(sum(v), len(v)) for v in groups.values()])
    samples = np.random.default_rng(SEED).integers(
        len(groups), size=(10000, len(groups))
    )
    num, den = totals[samples].sum(1).T
    return dict(
        cases=len(cases),
        matchups=len(groups),
        deals=len(deals),
        rescued_deals=len(rescued),
        lost_deals=len(hurt),
        errors=sum("error" in end for end in ends),
        teacher=int(teacher.sum()),
        single=int(single.sum()),
        hold=int(hold.sum()),
        gained=int((hold > single).sum()),
        lost=int((hold < single).sum()),
        difference=float((hold - single).mean()),
        interval95=np.quantile(num / den, [0.025, 0.975]).tolist(),
    )


def run(a, register_only):
    out, plan, texts, cases, results = register(a, register_only)
    print("Plan", plan, len(cases), "matched interventions", flush=True)
    if register_only:
        return
    files = {}
    ends = []
    spent = 0.0
    for i, c in enumerate(cases):
        f = out / f"{i:03}.json.gz"
        if not f.exists():
            t = cpu()
            game = simulate(c, texts)
            save(f, dict(plan=plan, index=i, game=game, cpu=cpu() - t))
        r = load(f)
        check(r["plan"] == plan and r["index"] == i, "stale case")
        files[f.name] = digest(f)
        ends.append(r["game"]["end"])
        spent += r["cpu"]
        print(i + 1, len(cases), len(r["game"]["changes"]), round(spent, 3), flush=True)
    verified = {}
    for i, (c, end) in enumerate(zip(cases, ends, strict=True)):
        original, alternative = results[c["seed"], c["index"]]
        if i and "error" not in end and end["winner"] == original == alternative:
            continue
        f = out / f"{i:03}.json.gz"
        check(files[f.name] == digest(f), "changed evidence")
        record = load(f)["game"]
        g = out / f"check-{i:03}.json.gz"
        if not g.exists():
            t = cpu()
            replay = simulate(c, texts, record["changes"])
            check(replay == record, "independent terminal mismatch")
            save(g, dict(plan=plan, source=files[f.name], game=replay, cpu=cpu() - t))
        d = load(g)
        check(
            d["plan"] == plan and d["source"] == files[f.name] and d["game"] == record,
            "stale verification",
        )
        verified[g.name] = digest(g)
        spent += d["cpu"]
    summary = summarize(cases, ends, results)
    report = dict(plan=plan, files=files, verified=verified, cpu=spent, summary=summary)
    f = out / "result.json"
    if f.exists():
        check(load(f) == report, "different result")
    else:
        tmp = f.with_suffix(".tmp")
        tmp.write_text(json.dumps(report, indent=2) + "\n")
        tmp.replace(f)
    print(summary)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
