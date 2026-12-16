"""Compare end-to-end CPU inference with the same compact observation payloads."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import random
import time
import numpy as np
import torch
from scale125 import load
from jepa_league import load_player


def measure(players):
    rng = random.Random(125)
    inputs = []
    for i in range(48):
        g = load(i)[5]
        if not g["error"]:
            inputs.extend(
                {"x": r["x"]}
                for r in random.Random(g["seed"]).sample(
                    g["rows"], min(6, len(g["rows"]))
                )
            )
    rng.shuffle(inputs)
    result = {}
    times = defaultdict(list)
    for name, player in players.items():
        nets = [player.net]
        if getattr(player, "base", None) is not None:
            nets.append(player.base.net)
        if getattr(player, "dynamics", None) is not None:
            nets.extend([player.dynamics, player.critic])
        result[name] = dict(
            parameters=sum(p.numel() for net in nets for p in net.parameters()),
            policy_only=getattr(player, "compact", False),
        )
    for r in inputs[:12] + inputs:
        order = list(players)
        rng.shuffle(order)
        for name in order:
            start = time.thread_time_ns()
            [(value, prob, belief)] = players[name]([r])
            times[name].append((time.thread_time_ns() - start) / 1e6)
            if len(prob) != bytes.fromhex(r["x"])[4] or not np.isclose(sum(prob), 1.0):
                raise ValueError("invalid inference")
    for name in players:
        median, p90 = np.percentile(times[name][12:], [50, 90]).tolist()
        result[name].update(median_ms=median, p90_ms=p90)
    return dict(rows=len(inputs), threads=torch.get_num_threads(), models=result)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("out", type=Path)
    p.add_argument("models", nargs="+")
    args = p.parse_args()
    results = measure({name: load_player(name) for name in args.models})
    with args.out.open("x") as f:
        json.dump(results, f, indent=2)
    print(results)
