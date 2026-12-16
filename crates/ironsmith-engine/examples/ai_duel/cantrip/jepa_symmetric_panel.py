"""Complete only the missing draws on the original training panel. Keep outcome signs sealed."""

from pathlib import Path
import sys
import torch
from collections import Counter
from jepa_features import digest
from jepa_frontier import load, check
from jepa_hand_panel import setup, reference
from jepa_hand_player import Memory, WeightedHost
from jepa_match import Watch
from jepa_pool_plan import register as pool_inputs
from jepa_resample_run import audit
from jepa_symmetric import FIVE, live, needs_extra, reuse, verify_extra
from jepa_views import Views
from jepa_wide_duels import cpu
from jepa_worlds import Host, MODE, check_root, fingerprint, manifest, read, save

HERE = Path(__file__).resolve().parent
ARMS = {"uniform": "resample", "history": "hand-panel"}


def archive(a, cases, weights):
    records = {}
    jobs = {}
    for arm, folder in ARMS.items():
        report = load(a / folder / "result.json")
        check(
            report["requests"] == 201
            and len(report["files"]) == len(cases) == 123
            and report["plan"] == digest(a / folder / "settings.json"),
            "wrong count",
        )
        for i, c in enumerate(cases):
            check(192 <= c["file"] < 304, "outside training comparison")
            name = f"{i:03}.json.gz"
            p = a / folder / name
            check(digest(p) == report["files"][name], "changed evidence")
            data = read(p)
            audit(c, data, report["plan"], weights)
            for q, v in zip(c["queries"], data["results"], strict=True):
                key = (arm, q["id"])
                check(key not in records, "duplicate")
                records[key] = v
                r = v["record"]
                if not q["broad"]:
                    continue
                if needs_extra(r):
                    jobs.setdefault(i, []).append([q["id"], arm])
                else:
                    s = reuse(r, weights)
                    check(
                        (s["status"] == "change")
                        == (r["arms"][FIVE]["status"] == "change"),
                        "unexpected change without new evidence",
                    )
    check(len(records) == 402, "missing evidence")
    return records, {i: sorted(v) for i, v in sorted(jobs.items())}


def register(a):
    cases = pool_inputs(a)
    _, old, weights, prior = setup(a)
    check(old == cases, "changed comparison")
    rows, jobs = archive(a, cases, weights)
    out = a / "symmetric"
    inputs = [
        "pool/settings.json",
        "pool/audit.json",
        "resample-panel/deals/settings.json",
        "hand-panel/result.json",
        "resample/result.json",
        "triage/predictions.npz",
        "actor-extend",
    ]
    manifest(
        out,
        dict(
            inputs={k: digest(a / k) for k in inputs},
            source={
                k: digest(HERE / k)
                for k in (
                    "jepa_symmetric.py",
                    "jepa_symmetric_panel.py",
                    "test_jepa_symmetric.py",
                )
            },
            base="v90",
            queue=[dict(case=i, requests=v) for i, v in jobs.items()],
            rule="One alternate versus v115. Up to four attempted draws. Stop after the first gap below -0.01. Otherwise require two valid samples and keep the original floor -0.01 and mean margin 0.032, regardless of order. Recompute the original first draw for every extension.",
            primary="History sampler, symmetric minus original five-turn rule, net rescues over the broad menu. Resample all 110 training matchup groups including zeros, 10000 replicates with seed 9713.",
            secondary="Uniform sampler, first-draw-only and both draws >= 0.016 with original mean. Count changed decisions, distinct deals, simulated prompts, missing draws and incomplete votes. Resample all 406 deals separately with seed 9714.",
            scope="Prior evidence was inspected. This is a training study on 2388 alternatives. Only 201 have nonzero outcomes. No win rate or average game cost estimate. Freeze votes before outcome join.",
        ),
    )
    return out, cases, weights, prior, rows, jobs


def process(a, c, queue, encoder, weights, prior, rows, plan):
    start = cpu()
    ref = reference(a, c)
    targets = {
        q["index"]: q for q in c["queries"] if any(pair[0] == q["id"] for pair in queue)
    }
    check(len(targets) == len({k for k, _ in queue}), "repeated prompt")
    m = [Memory(0), Memory(1)]
    native = Host("train.json", c["pair"], "115", MODE, actor=a / "actor-extend")
    results = []
    try:
        h = Watch(native, segments=True)
        row = h.ask("start", c["seed"], 2)
        for j in range(max(targets) + 1):
            check_root(ref[j], row)
            mem = m[row["actor"]]
            mem.observe(row)
            if j in targets:
                q = targets[j]
                k = q["id"]
                check(
                    q["broad"]
                    and row["actor"] == q["seat"]
                    and q["obs"] == fingerprint(row)
                    and row["base"] == q["choices"][0]
                    and row["turn"] == q["turn"]
                    and row["ask"] == q["ask"],
                    "different root",
                )
                for ident, arm in queue:
                    if ident != k:
                        continue
                    old = rows[arm, k]
                    host = h
                    if arm == "history":
                        estimate = prior.predict(mem, row)
                        check(estimate == old["prior"], "changed prior")
                        host = WeightedHost(h, estimate["weights"])
                    result = live(host, encoder, row, q["choices"][1], weights)
                    verify_extra(old["record"], result, weights)
                    results.append(dict(id=k, arm=arm, index=j, record=result))
            if j < max(targets):
                row = h.ask("play", row["base"])
    finally:
        native.close()
    return dict(plan=plan, results=results, seconds_cpu=cpu() - start)


def validate(d, c, queue, rows, weights, plan):
    check(d["plan"] == plan and 0 <= d["seconds_cpu"] < float("inf"), "wrong plan")
    check(
        sorted([r["id"], r["arm"]] for r in d["results"]) == queue, "missing or extra"
    )
    for r in d["results"]:
        old = rows[r["arm"], r["id"]]
        check(
            r["index"] == old["index"]
            and any(
                q["id"] == r["id"] and q["index"] == r["index"] for q in c["queries"]
            ),
            "different index",
        )
        verify_extra(old["record"], r["record"], weights)


def run(a, register_only=False, smoke=False):
    torch.set_num_threads(1)
    check(register_only or (a / "symmetric/settings.json").is_file(), "register first")
    out, cases, weights, prior, rows, jobs = register(a)
    plan = digest(out / "settings.json")
    print(
        plan,
        len(jobs),
        dict(Counter(k for v in jobs.values() for _, k in v)),
        flush=True,
    )
    if register_only:
        return
    encoder = Views(a)
    files = {}
    total = 0
    for i, queue in jobs.items():
        p = out / f"{i:03}.json.gz"
        if not p.exists():
            save(p, process(a, cases[i], queue, encoder, weights, prior, rows, plan))
        data = read(p)
        validate(data, cases[i], queue, rows, weights, plan)
        files[p.name] = digest(p)
        total += data["seconds_cpu"]
        print(len(files), len(jobs), i, len(queue), round(total, 3), flush=True)
        if smoke:
            return
    manifest(out / "complete", dict(plan=plan, files=files, seconds_cpu=total))


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv, "--smoke" in sys.argv)
