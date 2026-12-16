"""Direct A versus B on held-out mainboards. One matched deal per job."""

import argparse
import hashlib
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

from arena125 import duel
from evaluate import jobs
from search import Host, Inference


def summarize(deals):
    # A failed game excludes the entire deal from the paired estimate.
    complete = [d for d in deals if all(g["error"] is None for g in d["games"])]
    result = dict(
        deals=len(deals), complete=len(complete), errors=len(deals) - len(complete)
    )
    if not complete:
        return result
    scores = np.array(
        [
            [
                0.5 if g["winner"] is None else float(g["winner"] == i)
                for i, g in enumerate(d["games"])
            ]
            for d in complete
        ]
    )
    boot = np.random.default_rng(125).choice(scores.mean(1), size=(10000, len(scores)))
    result.update(
        B_wins=int((scores == 1).sum()),
        A_wins=int((scores == 0).sum()),
        draws=int((scores == 0.5).sum()),
        B_score=float(scores.mean()),
        interval95=np.quantile(boot.mean(1), [0.025, 0.975]).tolist(),
    )
    return result


def run(out, count, workers):
    panel = list(jobs())
    if not 0 < count <= len(panel):
        raise ValueError("invalid deal count")
    files = [out / "A.pt", out / "B.pt"]
    nets = [Inference(path) for path in files]
    hashes = {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in files}
    folder = out / f"arena-{count}"
    folder.mkdir()

    def play(job):
        i, group, fmt, file, pair, _ = job
        seed = 126800000 + i * 101
        games = []
        for seat in (0, 1):
            h = Host(file, pair, "115", "serve125")
            try:
                # Both seats use identical v115 fallback and zero search budget.
                games.append(duel(h, nets if seat else nets[::-1], seed, 2, 0))
            finally:
                h.close()
        record = dict(
            file=file, pair=pair, seed=seed, group=group, format=fmt, games=games
        )
        (folder / f"{i:03}.json").write_text(json.dumps(record))
        print(i, fmt, [g["error"] or g["winner"] for g in games], flush=True)
        return record

    with ThreadPoolExecutor(workers) as pool:
        deals = list(pool.map(play, panel[:count]))
    result = dict(summarize(deals), hashes=hashes)
    (folder / "results.json").write_text(json.dumps(result, indent=2) + "\n")
    print(result)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--count", type=int, default=12)
    p.add_argument("--workers", type=int, default=2)
    run(**vars(p.parse_args()))
