"""Independent balanced confirmation of an eligible development result.

Run as a standalone process, never within a training server. Each numbered
attempt commits a new seed family and one fixed checkpoint to the register.
"""

import argparse
from pathlib import Path
import json
import os
import torch
import scratch as s


def confirm(root, checkpoint, count, attempt, workers):
    assert count >= 256 and count % 128 == 0
    assert 0 <= attempt < 10000
    name = f"{checkpoint}-ui-{count}"
    panel = root / "dev" / name
    record = json.loads((panel / "summary.json").read_text())
    schedule = json.loads((panel / "schedule.json").read_text())
    fingerprint = s.digest(root / f"{checkpoint}.pt")
    if schedule["checkpoint"] != fingerprint:
        raise ValueError("development checkpoint mismatch")
    if (
        record["wins"] * 5 < 3 * count
        or record["scheduled"] != count
        or record["complete_pairs"] != count // 2
        or record["errors"]
    ):
        raise ValueError("development panel does not qualify")
    seed = 1900000000 + attempt * 2048
    folder = s.ROOT / "confirmations" / str(attempt)
    cfg = dict(
        seed=seed,
        checkpoint=fingerprint,
        actor=s.digest(root / "actor"),
        pool=s.digest(root / "pool.json"),
        pilot=s.digest(root / "pilot.json"),
        panel=str(panel),
        games=1024,
    )
    if not folder.exists():
        folder.mkdir(parents=True)
        s.atomic(folder / "commitment.json", cfg)
    if json.loads((folder / "commitment.json").read_text()) != cfg:
        raise ValueError("attempt already assigned")
    for f in ["actor", "pilot.json", "pool.json", f"{checkpoint}.pt"]:
        out = folder / f
        if not out.exists():
            os.link(root / f, out)
        assert s.digest(out) == s.digest(root / f)
    if not (folder / "latest.pt").exists():
        os.link(folder / f"{checkpoint}.pt", folder / "latest.pt")
    s.DEV = seed
    s.evaluate(folder, checkpoint, "ui", 1024, workers)
    result = folder / "dev" / f"{checkpoint}-ui-1024" / "summary.json"
    if result.exists():
        data = json.loads(result.read_text())
        eligible = (
            data["complete_pairs"] == 512 and not data["errors"] and data["wins"] >= 615
        )
        s.atomic(folder / "result.json", dict(meets_target=eligible, metrics=data))


if __name__ == "__main__":
    torch.set_num_threads(1)
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("checkpoint")
    p.add_argument("--count", type=int, required=True)
    p.add_argument("--attempt", type=int, required=True)
    p.add_argument("--workers", type=int, default=7)
    confirm(**vars(p.parse_args()))
