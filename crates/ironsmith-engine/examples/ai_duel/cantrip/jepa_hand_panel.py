"""Test the history sampler against uniform on matched training interventions."""

from collections import Counter
from pathlib import Path
import sys, json
import numpy as np
import torch
from jepa_breadth import options
from jepa_frontier import check, load
from jepa_features import digest
from jepa_match import Watch
from jepa_hand_player import Memory, Prior, WeightedHost
from jepa_hand_fit import restore
from jepa_hand_refit import split, key
from jepa_boundaries import schedule
from jepa_resample import query, verify
from jepa_resample_run import register, confirm, audit
from jepa_resample_report import status, interval, measure, METHODS
from jepa_views import Views
from jepa_wide_duels import cpu
from jepa_worlds import Host, MODE, check_root, read, save, manifest, fingerprint

HERE = Path(__file__).resolve().parent


def setup(a):
    cases, weights = register(a)
    data = a / "hand-refit"
    r = load(data / "result.json")
    src = load(data / "settings.json")
    base = load(a / "hand-study/settings.json")
    jobs = schedule(4)
    chosen, held = split(jobs)
    check(
        r["settings"] == digest(data / "settings.json")
        and r["weights"] == digest(data / "history.pt")
        and src["original"] == digest(a / "hand-study/settings.json")
        and src["data"] == digest(a / "hand-data/result.json")
        and src["program"] == digest(HERE / "jepa_hand_refit.py")
        and src["inputs"] == digest(a / "resample-panel/deals/settings.json")
        and set(src["jobs"]) <= set(chosen.tolist())
        and all(key(j) in held for j in cases),
        "bad sampler split or model",
    )
    for fn, sha in {
        **base["code"],
        **load(a / "hand-data/settings.json")["files"],
    }.items():
        check(sha == digest(HERE / fn), "changed hand feature or training code")
    prior = Prior(restore(data / "history.pt", "history", r["settings"]))
    out = a / "hand-panel"
    manifest(
        out,
        dict(
            program={
                fn: digest(HERE / fn)
                for fn in (
                    "jepa_hand_panel.py",
                    "jepa_hand_player.py",
                    "test_jepa_hand_player.py",
                    "jepa_resample_report.py",
                    "jepa_extension_random.py",
                    "jepa_distance.py",
                )
            },
            refit=digest(data / "result.json"),
            uniform=digest(a / "resample/settings.json"),
            reference=digest(a / "triage/predictions.npz"),
            primary=src["decision"],
            policy="Use the current observation and the first observed decision on each of up to three prior consecutive turns of the acting player. Keep the uniform prior on incomplete, empty, oversized or fully known hands. Same v115, actor, source prompts, salts, competing actions, depth rules, votes and thresholds as uniform. Only prior rates change. Scores joined only at completion.",
            scope="Training intervention comparison. Includes the same 2187 zero effects. Separate unmatched hidden draws and incomplete checks. Simulation cost includes the v115 prefix and one independent repeat. No full-game or arm speed conclusion.",
        ),
    )
    return out, cases, weights, prior


def reference(a, case):
    p = a / "card-games-0" / f'{case["file"]:04}.json.gz'
    check(digest(p) == case["sha"], "wrong teacher trace")
    g = read(p)[case["position"]]
    check(
        g["seed"] == case["seed"] and g["pair"] == case["pair"], "wrong deck or shuffle"
    )
    return g["rows"]


def process(a, case, plan, encoder, weights, prior, repeat):
    ref = reference(a, case)
    targets = {q["index"]: q for q in case["queries"]}
    check(len(targets) == len(case["queries"]), "duplicate intervention")
    start = cpu()
    seats = [Memory(0), Memory(1)]
    native = Host("train.json", case["pair"], "115", MODE, actor=a / "actor-extend")
    results = []
    direct = None
    try:
        host = Watch(native, segments=True)
        row = host.ask("start", case["seed"], 2)
        for index in range(max(targets) + 1):
            check_root(ref[index], row)
            memory = seats[row["actor"]]
            memory.observe(row)
            if index in targets:
                q = targets[index]
                base, alt = q["choices"]
                main, _, _, broad = options(row)
                check(
                    row["base"] == base
                    and q["obs"] == fingerprint(row)
                    and row["turn"] == q["turn"]
                    and row["actor"] == q["seat"]
                    and row["ask"] == q["ask"]
                    and (alt in main) == q["primary"]
                    and (alt in broad) == q["broad"],
                    "menu mismatch",
                )
                proposal = prior.predict(memory, row)
                trial = WeightedHost(host, proposal["weights"])
                result = query(trial, encoder, row, alt, weights)
                verify(result, weights)
                if repeat and direct is None and proposal["weights"]:
                    direct = confirm(trial, encoder, row, result, weights)
                results.append(
                    dict(index=index, id=q["id"], prior=proposal, record=result)
                )
            if index != max(targets):
                row = host.ask("play", row["base"])
    finally:
        native.close()
    return dict(plan=plan, seconds_cpu=cpu() - start, repeat=direct, results=results)


def check_prior(a, case, record, prior):
    ref = reference(a, case)
    for v in record["results"]:
        now = ref[v["index"]]
        # Rebuild by filtering the transcript for this acting seat first.
        m = Memory(now["actor"])
        for r in ref[: v["index"]]:
            if r["actor"] == now["actor"]:
                m.observe(r)
        expected = prior.predict(m, now)
        check(
            expected == v["prior"]
            and expected["frames"][-1] == v["record"]["observation"],
            "wrong memory or rates",
        )


def run(a, out, cases, weights, prior):
    plan = digest(out / "settings.json")
    encoder = Views(a)
    stats = Counter()
    direct = None
    seconds = 0.0
    files = {}
    for i, case in enumerate(cases):
        path = out / f"{i:03}.json.gz"
        if not path.exists():
            save(path, process(a, case, plan, encoder, weights, prior, direct is None))
        data = read(path)
        audit(case, data, plan, weights)
        check_prior(a, case, data, prior)
        files[path.name] = digest(path)
        if data["repeat"]:
            check(direct is None, "repeated twice")
            direct = data["repeat"]
        seconds += data["seconds_cpu"]
        stats.update(v["prior"]["mode"] for v in data["results"])
        print(
            i + 1,
            len(cases),
            sum(stats.values()),
            dict(stats),
            round(seconds, 2),
            flush=True,
        )
    check(direct and len(files) == 123 and sum(stats.values()) == 201, "missing probes")
    report = dict(
        plan=plan,
        files=files,
        repeat=direct,
        cpu_seconds=seconds,
        requests=sum(stats.values()),
        prior=stats,
    )
    (out / "result.tmp").write_text(json.dumps(report, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")


def report(a, out, cases, weights, prior):
    paths = [a / "resample", out]
    reports = [load(p / "result.json") for p in paths]
    tables = [{}, {}]
    errors = [Counter(), Counter()]
    for p, r in zip(paths, reports):
        check(
            r["plan"] == digest(p / "settings.json")
            and len(r["files"]) == len(cases)
            and r["requests"] == 201,
            "missing comparison arm",
        )
    for i, case in enumerate(cases):
        for side, p in enumerate(paths):
            r = reports[side]
            path = p / f"{i:03}.json.gz"
            check(digest(path) == r["files"][path.name], "corrupt sample")
            item = read(path)
            audit(case, item, r["plan"], weights)
            if side:
                check_prior(a, case, item, prior)
            for q, result in zip(case["queries"], item["results"], strict=True):
                k = q["id"]
                rec = result["record"]
                check(k not in tables[side], "duplicate ID")
                errors[side].update(rec["errors"])
                tables[side][k] = dict(
                    deal=case["seed"],
                    seat=q["seat"],
                    turn=q["turn"],
                    primary=q["primary"],
                    broad=q["broad"],
                    arms=rec["arms"],
                )
                if side and not result["prior"]["weights"]:
                    check(tables[0][k] == tables[1][k], "changed fallback decision")
    # Both arms finished, both full audits passed. Only now attach the offline labels.
    check(
        digest(a / "triage/predictions.npz")
        == load(out / "settings.json")["reference"],
        "labels changed",
    )
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as data:
        pred = dict(data)
    table = [measure(t, pred) for t in tables]
    control = load(a / "resample-report/result.json")
    check(
        table[0]["methods"] == control["methods"]
        and control["source"] == digest(paths[0] / "result.json"),
        "different uniform reference",
    )
    diff = {}
    for policy in METHODS:
        vote = np.zeros((2, len(pred["y"])), dtype=int)
        counts = [Counter(), Counter()]
        for j, t in enumerate(tables):
            for k, v in t.items():
                code = status(policy, v["arms"], v["primary"], v["broad"])
                vote[j, k] = int(code == "change")
                counts[j][code] += 1
        shift = vote[1] - vote[0]
        diff[policy] = dict(
            **interval(shift * pred["y"], pred["group"]),
            changed_votes=int(np.count_nonzero(shift)),
            counts=dict(uniform=counts[0], history=counts[1]),
        )
    result = dict(
        primary=diff["switch"],
        paired=diff,
        uniform=table[0],
        history=table[1],
        errors=dict(uniform=errors[0], history=errors[1]),
        inputs=[digest(p / "result.json") for p in paths],
    )
    (out / "comparison.json").write_text(json.dumps(result, indent=2) + "\n")
    print(result["primary"], flush=True)


def main():
    torch.set_num_threads(1)
    a = Path(sys.argv[1])
    check(
        "--register-only" in sys.argv or (a / "hand-panel/settings.json").exists(),
        "register first",
    )
    args = setup(a)
    if "--register-only" in sys.argv:
        return
    if "--report" not in sys.argv:
        run(a, *args)
    if (a / "resample-report/result.json").exists():
        report(a, *args)
    else:
        print("Uniform assessment is still pending.", flush=True)


if __name__ == "__main__":
    main()
