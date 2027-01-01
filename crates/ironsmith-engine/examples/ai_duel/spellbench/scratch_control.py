"""Replay the opponent schedule from an experimental continuation, retaining the original architecture."""

from pathlib import Path
import argparse, json, os, shutil
from scratch import atomic, read, digest


def matching(root, branch, dest, n):
    dest.mkdir(parents=True, exist_ok=False)
    data = read(root / f"{n}.pt")
    assert data["state"]["done"] == n
    assert (
        digest(root / f"{n}.pt")
        == json.loads((branch / "config.json").read_text())["parent_hash"]
    )
    for f in ["actor", "pool.json", "pilot.json", "source.diff", "validation.jsonl.gz"]:
        os.link(root / f, dest / f)
    for i in range(0, n + 1, 1000):
        os.link(root / f"{i}.pt", dest / f"{i}.pt")
    for f in ["scratch.py", "scratch_control.py", "scratch_probes.py"]:
        shutil.copy2(Path(__file__).with_name(f), dest / f)
    schedule = {
        str(g["seed"]): dict(pair=g["pair"], roles=g["roles"])
        for f in sorted(branch.glob("batch-*.json"))
        for g in json.loads(f.read_text())
    }
    assert schedule
    atomic(dest / "assigned-roles.json", schedule)
    config = json.loads((root / "config.json").read_text())
    config["hashes"].update(
        {f: digest(dest / f) for f in ["scratch.py", "assigned-roles.json"]}
    )
    config.update(
        parent=str(root), parent_hash=digest(root / f"{n}.pt"), matched_to=str(branch)
    )
    atomic(dest / "config.json", config)
    atomic(dest / "latest.pt", data)
    atomic(dest / "history.json", data["state"]["history"])


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for k in ["root", "branch", "dest"]:
        p.add_argument(k, type=Path)
    p.add_argument("--checkpoint", type=int, required=True)
    args = p.parse_args()
    matching(args.root, args.branch, args.dest, args.checkpoint)
