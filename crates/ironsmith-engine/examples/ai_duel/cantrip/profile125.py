"""Single-position forward cost on an identical, predecoded CPU sample."""

import json, random, time
from collections import defaultdict
from pathlib import Path
import numpy as np
import torch
from network import restore, decode
from scale125 import load, WIDTHS


@torch.inference_mode()
def run():
    nets = {w: restore(f"v125-{w}.pt") for w in WIDTHS}
    frames = []
    for i in range(48):
        g = load(i)[5]
        if g["error"]:
            continue
        # Sample evenly by game instead of overrepresenting unusually long games.
        for row in random.Random(g["seed"]).sample(g["rows"], min(6, len(g["rows"]))):
            frames.append(tuple(t.unsqueeze(0) for t in decode(row["x"])[0]))
    rng = random.Random(125)
    rng.shuffle(frames)
    times = defaultdict(list)
    for x in frames[:12] + frames:
        order = list(nets)
        rng.shuffle(order)
        for w in order:
            t = time.thread_time_ns()
            nets[w](*x)
            times[w].append((time.thread_time_ns() - t) / 1000.0)
    out = dict(
        samples=len(frames),
        threads=torch.get_num_threads(),
        microseconds={
            w: np.percentile(ts[12:], [50, 90]).tolist() for w, ts in times.items()
        },
    )
    Path("cpu.json").write_text(json.dumps(out, indent=2))
    print(out)


if __name__ == "__main__":
    run()
