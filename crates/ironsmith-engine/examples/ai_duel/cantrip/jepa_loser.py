"""Matched 60/20/20 control. No neural inference or short simulations."""

import argparse
from concurrent.futures import ProcessPoolExecutor, as_completed
import json
from pathlib import Path
import time

from jepa_active import Native, collect_game, cpu, read, save, schedule, validate
from jepa_active_report import count, metrics
from jepa_features import digest
from jepa_worlds import manifest


def panel(root, study):
    cfg = json.loads((study / "settings.json").read_text())
    actor = root / cfg.get("actor_name", "actor-stages")
    plan = cfg["plan"]
    if (
        plan != schedule((plan[0]["seed"] - 240000000) // 101, len(plan))
        or cfg["actor"] != digest(actor)
        or any(digest(k) != v for k, v in cfg["files"].items())
        or cfg["stages"][-1] != [152, 5]
    ):
        raise ValueError("changed or incompatible design")
    return actor, plan


def check(g, job):
    if (
        g["seed"] != job["seed"]
        or g["pair"] != job["pair"]
        or g["uniform"]
        or not g["loser"]
        or any(
            {"views", "impact", "priority", "family_rate", "proposal"} & r.keys()
            for r in g.get("trials", [])
        )
    ):
        raise ValueError("invalid loser control")
    validate(g)


def play(actor, job, path):
    if not path.exists():
        before, c = time.monotonic(), cpu()
        native = Native(actor, job)
        try:
            g, raw = collect_game(native, job["seed"], None, None, False, loser=True)
        finally:
            native.close()
        g.update(
            cpu=cpu() - c, seconds=time.monotonic() - before, uniform=False, loser=True
        )
        check(g, job)
        save(path, g, raw)
    g, _ = read(path)
    check(g, job)
    return digest(path), count(g)


def collect(root, study, out, workers):
    actor, plan = panel(root, study)
    manifest(
        out,
        dict(
            panel=digest(study / "settings.json"),
            actor=digest(actor),
            sources={
                k: digest(Path(__file__).with_name(k))
                for k in ("jepa_loser.py", "jepa_active.py", "jepa_active_report.py")
            },
            mixture=[0.60, 0.20, 0.20],
            stages=[[152, 5]],
            rng_stream=2,
            primary="supported rescues per combined CPU-hour",
            support=dict(complete=3, net=2, worlds=5, attempts=10, horizon=32),
            uncertainty="paired bootstrap of whole deals, 10000 draws, seed 8525",
        ),
    )
    paths = [out / f"{i:05}-2.npz" for i in range(len(plan))]
    files = {}
    stats = [None] * len(plan)
    with ProcessPoolExecutor(workers) as pool:
        pending = {
            pool.submit(play, actor, job, paths[i]): i for i, job in enumerate(plan)
        }
        try:
            for f in as_completed(pending):
                i = pending[f]
                files[paths[i].name], stats[i] = f.result()
                print(len(files), len(plan), flush=True)
        finally:
            for f in pending:
                f.cancel()
    report = dict(
        settings=digest(out / "settings.json"), files=files, loser=metrics(stats)
    )
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report["loser"], flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "study", "out"):
        p.add_argument(name, type=Path)
    p.add_argument("--workers", type=int, default=1)
    collect(**vars(p.parse_args()))
