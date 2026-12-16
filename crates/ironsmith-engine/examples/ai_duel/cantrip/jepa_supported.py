"""Compare all three samplers on the same deals, charging verification CPU."""

import argparse
from collections import Counter
from concurrent.futures import ProcessPoolExecutor, as_completed
from itertools import combinations
import json
from pathlib import Path
import random
import time
import numpy as np

from jepa_active import validate, read
from jepa_active_report import count, metrics
from jepa_active_verify import rescue, run, WORLDS, ATTEMPTS, HORIZON
from jepa_features import digest
from jepa_loser import panel, check
from jepa_worlds import manifest

ARMS = ("active", "loser", "uniform")
SUFFIX = dict(active=0, uniform=1, loser=2)


def evaluate(c, checks):
    row = Counter(c)
    row["combined_cpu"] = c["cpu"]
    row["distinct_deals_with_rescue"] = int(c["rescues"] > 0)
    if len(checks) != c["rescues"]:
        raise ValueError("missing checks")
    for r in checks:
        row["verification_cpu"] += r["cpu"]
        row["combined_cpu"] += r["cpu"]
        row[r["category"]] += 1
        for k, v in r["counts"].items():
            row["sample_" + k] += v
        for x in r["samples"]:
            if "error" in x:
                row["error_" + x["error"]] += 1
    row["supported_deals"] = int(row["supported"] > 0)
    return row


def bootstrap(rows):
    if set(rows) != set(ARMS) or len({len(x) for x in rows.values()}) != 1:
        raise ValueError("unmatched arms")
    n = len(rows[ARMS[0]])
    rng = np.random.default_rng(8525)
    idx = rng.integers(n, size=(10000, n))
    result = {}
    samples = {}

    def interval(x):
        return np.quantile(x, [0.025, 0.975]).tolist()

    for arm in ARMS:
        c = rows[arm]
        total = Counter()
        for row in c:
            total.update(row)

        def array(key):
            return np.asarray([x[key] for x in c], float)

        secs = array("combined_cpu")
        if (secs <= 0).any():
            raise ValueError("missing CPU time")
        stats = dict(counts=total, collection=metrics(c))
        samples[arm] = {}
        for metric in ("supported", "supported_deals"):
            num = array(metric)
            key = metric + "_per_cpu_hour"
            stats[key] = float(3600 * num.sum() / secs.sum())
            samples[arm][key] = 3600 * num[idx].sum(axis=1) / secs[idx].sum(axis=1)
            stats[key + "_interval95"] = interval(samples[arm][key])
        result[arm] = stats
    contrasts = {}
    for a, b in combinations(ARMS, 2):
        contrasts[a + "_minus_" + b] = {
            key: dict(
                difference=result[a][key] - result[b][key],
                interval95=interval(samples[a][key] - samples[b][key]),
            )
            for key in samples[a]
        }
    return dict(**result, contrasts=contrasts)


def same_teacher(records):
    refs = [
        (
            x["seed"],
            x["pair"],
            x["end"],
            x.get("teacher"),
            x.get("candidates"),
            x.get("stages", [{}])[0].get("ids") if x.get("stages") else [],
        )
        for x in records
    ]
    if len(refs) != 3 or not refs[0] == refs[1] == refs[2]:
        raise ValueError("teacher, deal or candidate pool differs")


def load_jobs(root, study, loser, out):
    actor, plan = panel(root, study)
    cfg = json.loads((loser / "settings.json").read_text())
    if (
        cfg["panel"] != digest(study / "settings.json")
        or cfg["actor"] != digest(actor)
        or cfg["support"]
        != dict(complete=3, net=2, worlds=WORLDS, attempts=ATTEMPTS, horizon=HORIZON)
    ):
        raise ValueError("incompatible control")
    sources = {}
    reports = {}
    for folder in (study, loser):
        report = json.loads((folder / "result.json").read_text())
        if digest(folder / "settings.json") != report["settings"]:
            raise ValueError("changed settings")
        reports[folder] = report
        sources[folder.name] = digest(folder / "result.json")
    manifest(
        out,
        dict(
            sources=sources,
            actor=digest(actor),
            plan=plan,
            criterion=cfg["support"],
            uncertainty=cfg["uncertainty"],
            code={
                k: digest(Path(__file__).with_name(k))
                for k in (
                    "jepa_supported.py",
                    "jepa_active_verify.py",
                    "jepa_active.py",
                    "jepa_loser.py",
                    "jepa_active_report.py",
                )
            },
        ),
    )
    data = {arm: [] for arm in ARMS}
    tasks = []
    for i, job in enumerate(plan):
        records = []
        for arm in ARMS:
            folder = loser if arm == "loser" else study
            name = folder / f"{i:05}-{SUFFIX[arm]}.npz"
            if digest(name) != reports[folder]["files"][name.name]:
                raise ValueError("changed simulation")
            g, raw = read(name)
            if arm == "loser":
                check(g, job)
            elif g["uniform"] != (arm == "uniform") or g.get("loser"):
                raise ValueError("wrong study arm")
            validate(g)
            records.append(g)
            data[arm].append(count(g))
            for r in g.get("trials", []):
                if rescue(g, r):
                    tasks.append(
                        (
                            actor,
                            job,
                            arm,
                            r,
                            raw[r["row"]["x"]],
                            out / f"{name.stem}-{r['id']}.json",
                        )
                    )
        same_teacher(records)
    for arm, c in data.items():
        if metrics(c) != reports[loser if arm == "loser" else study][arm]:
            raise ValueError("changed CPU or discovery counts")
    # Interleave arms to distribute periods of high contention. Sample salts
    # depend only on the visible observation, never on which arm selected it.
    random.Random(5139).shuffle(tasks)
    return plan, data, tasks


def verify(root, study, loser, out, workers, wait=False):
    if wait:
        while any(not (folder / "result.json").exists() for folder in [study, loser]):
            time.sleep(30)
    plan, data, tasks = load_jobs(root, study, loser, out)
    print(len(tasks), "observed rescues", flush=True)
    checks = {}
    salts = {}
    files = {}
    with ProcessPoolExecutor(workers) as pool:
        jobs = {pool.submit(run, *t): t for t in tasks}
        for i, f in enumerate(as_completed(jobs), 1):
            r = f.result()
            *_, raw, path = jobs[f]
            files[path.name] = digest(path)
            checks.setdefault((r["arm"], r["seed"]), []).append(r)
            # Recover the same salt per observation and sample ordinal.
            for j, x in enumerate(r["samples"]):
                if "salt" in x and salts.setdefault((raw, j), x["salt"]) != x["salt"]:
                    raise ValueError("unpaired sample stream")
            print(i, len(tasks), r["arm"], r["category"], flush=True)
    rows = {
        arm: [
            evaluate(c, checks.get((arm, job["seed"]), []))
            for job, c in zip(plan, items, strict=True)
        ]
        for arm, items in data.items()
    }
    result = bootstrap(rows)
    result.update(files=files, settings=digest(out / "settings.json"), deals=rows)
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    for arm in ARMS:
        c = result[arm]
        print(
            arm,
            c["supported_per_cpu_hour"],
            c["counts"].get("supported", 0),
            c["counts"]["supported_deals"],
        )
    print(result["contrasts"])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "study", "loser", "out"):
        p.add_argument(name, type=Path)
    p.add_argument("--workers", type=int, default=2)
    p.add_argument("--wait", action="store_true")
    verify(**vars(p.parse_args()))
