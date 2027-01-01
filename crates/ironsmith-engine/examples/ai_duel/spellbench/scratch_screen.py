"""Evaluate a frozen combat policy using the native paired benchmark."""

import argparse
from pathlib import Path
import torch
from scratch import evaluate
from scratch_probes import probe

if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=5)
    p.add_argument("--opponent", default="12000")
    p.add_argument("--count", type=int, default=256)
    args = p.parse_args()
    torch.set_num_threads(1)
    if not (args.root / "probe-effect.json").exists():
        probe(args.root, "effect")
    evaluate(args.root, "effect", args.opponent, args.count, args.workers)
