"""Fork a numbered training snapshot without touching archived state."""

import argparse, json, os, shutil
from pathlib import Path
from scratch import read, atomic, digest


def fork(parent, dest, n, scale, challenger=None):
    source = parent / f"{n}.pt"
    ck = read(source)
    assert ck["state"]["done"] == n and scale > 0 and n % 1000 == 0
    for group in ck["optimizer"]["param_groups"]:
        group["lr"] *= scale
    if "affinity_lr" in ck["state"]:
        ck["state"]["affinity_lr"] *= scale
    dest.mkdir(exist_ok=False)
    for f in [
        "actor",
        "pool.json",
        "pilot.json",
        "validation.jsonl.gz",
        "source.diff",
    ] + [f"{i}.pt" for i in range(0, n + 1, 1000)]:
        os.link(parent / f, dest / f)
    for f in Path(__file__).parent.glob("scratch*.py"):
        shutil.copy2(f, dest / f.name)
    cfg = json.loads((parent / "config.json").read_text())
    cfg.update(
        parent=str(parent),
        parent_hash=digest(source),
        scale=scale,
        optimizer_rates=[g["lr"] for g in ck["optimizer"]["param_groups"]],
    )
    cfg["hashes"].update({f.name: digest(f) for f in dest.glob("scratch*.py")})
    if challenger is not None:
        assert "challenger" not in ck["state"]
        aux = read(challenger)
        assert aux["state"]["cards"] == ck["state"]["cards"]
        assert aux["state"]["done"] <= n and "effect" in aux
        os.link(challenger, dest / "effect.pt")
        ck["state"]["challenger"] = digest(challenger)
        cfg["challenger"] = dict(
            source=str(challenger),
            digest=digest(challenger),
            mode="greedy",
            per_seat="batch // 10",
        )
    elif "challenger" in ck["state"]:
        os.link(parent / "effect.pt", dest / "effect.pt")
    atomic(dest / "config.json", cfg)
    atomic(dest / "latest.pt", ck)
    atomic(dest / "history.json", ck["state"]["history"])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["parent", "dest"]:
        p.add_argument(k, type=Path)
    p.add_argument("--n", type=int, required=True)
    p.add_argument("--scale", type=float, default=1)
    p.add_argument("--challenger", type=Path)
    fork(**vars(p.parse_args()))
