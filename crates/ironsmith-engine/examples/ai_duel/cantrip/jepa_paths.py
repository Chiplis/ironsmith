"""Build complete paths from paired training actions, including early finishes."""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
import torch

from jepa_advantage import points
from jepa_contrast import groups
from jepa_deltas import check_game, jobs
from jepa_dual import DualRater
from jepa_features import digest
from jepa_joint_outcomes import Guide
from jepa_race import assets
from jepa_siblings import LIMIT, SPLIT
from jepa_views import evidence
from jepa_worlds import manifest, read

STEPS = 5


def timeline(line, start, seat, lookup, steps=STEPS):
    """Only a branch ending strictly before a boundary can have its final score there."""
    end = line["end"]
    if "winner" not in end or end["turn"] < start or seat not in (0, 1):
        raise ValueError("unfinished or malformed trajectory")
    turns = {}
    for b in line["turns"]:
        t = b["turn"]
        if t in turns or t > end["turn"] or len(b["x"]) != 2:
            raise ValueError("invalid boundary")
        turns[t] = b["x"]
    seq = []
    for t in range(start + 1, start + 1 + steps):
        if t > end["turn"]:
            seq.append((-1, -1))
        elif t not in turns:
            raise ValueError("gap before terminal")
        else:
            seq.append(tuple(lookup(turns[t][i], i) for i in (seat, 1 - seat)))
    return seq


def gather(game, lookup):
    if "winner" not in game["end"]:
        return
    for b in game["branches"]:
        if "winner" not in b["end"]:
            continue
        seat, t = b["seat"], b["turn"]
        y = [points(p["end"]["winner"], seat) for p in (game, b)]
        turns = [timeline(p, t, seat, lookup) for p in (game, b)]
        yield game["seed"], t, seat, y, turns


def boundary_index(shard, f):
    b = shard["examples"]
    b = b[b["action"] < 0]
    ids, first, inverse = np.unique(b["state"], return_index=True, return_inverse=True)
    if not np.array_equal(inverse.reshape(-1), f["state"]) or len(ids) != len(f["x"]):
        raise ValueError("misaligned boundary features")
    index = {
        bytes(key): (j, int(b["seat"][k]))
        for j, (k, key) in enumerate(zip(first, shard["ids"][ids], strict=True))
    }
    if len(index) != len(ids):
        raise ValueError("nonunique state digest")

    def lookup(hexstr, seat):
        key = hashlib.blake2b(bytes.fromhex(hexstr), digest_size=16).digest()
        idx, expected = index[key]
        if expected != seat:
            raise ValueError("wrong seat for boundary")
        return idx

    return lookup


@torch.inference_mode()
def encode(x, idx, y, guide, joint):
    # The truth array is indexed only on completed leaves. Opposing private
    # features describe simulated branches, never the rival in the live duel.
    end = idx[..., 0] < 0
    if (
        not np.array_equal(end, idx[..., 1] < 0)
        or np.any(idx < -1)
        or np.any(idx >= len(x))
    ):
        raise ValueError("missing or unmatched perspective")
    values = np.empty((*end.shape, 3), dtype=np.float32)
    values[end] = np.broadcast_to(y[:, :, None], end.shape)[end, None]
    if (~end).any():
        table = torch.from_numpy(x)
        guide_p = guide(table).numpy()
        own, opp = idx[~end].T
        pairs = table[idx[~end], : guide.width]
        dual = torch.stack([net(pairs).sigmoid() for net in joint.nets]).mean(0).numpy()
        values[~end] = np.column_stack((guide_p[own], 1 - guide_p[opp], dual))
    if not np.isfinite(values).all() or (values < 0).any() or (values > 1).any():
        raise ValueError("bad evaluator")
    return values, end


def spec(root):
    folder = root / "siblings-38"
    s = json.loads((folder / "settings.json").read_text())
    results = json.loads((folder / "result.json").read_text())
    if (
        s["shards"]
        != json.loads((root / "scale-38x25/settings.json").read_text())["models"][
            "jepa"
        ]["shards"][:LIMIT]
        or s["assets"] != assets()
        or s["split"] != SPLIT
        or len(s["shards"]) != LIMIT
        or results["settings"] != digest(folder / "settings.json")
        or len(results["parts"]) != LIMIT
        or any(digest(Path(__file__).with_name(f)) != h for f, h in s["code"].items())
    ):
        raise ValueError("unverified training features")
    return dict(
        schema=1,
        split=SPLIT,
        steps=STEPS,
        shards=s["shards"],
        features=[p["sha"] for p in results["parts"]],
        models=evidence(root),
        assets=s["assets"],
        code={
            n: digest(Path(__file__).with_name(n))
            for n in [
                "jepa_paths.py",
                "jepa_deltas.py",
                "jepa_joint_outcomes.py",
                "jepa_dual.py",
                "jepa_contrast.py",
                "jepa_advantage.py",
                "jepa_views.py",
            ]
        },
    )


def build(root, out):
    torch.set_num_threads(1)
    plan = spec(root)
    manifest(out, plan)
    schedule = jobs(0)
    mapping = groups(plan["shards"], SPLIT)
    guide, joint = Guide(root), DualRater(root / "dual.pt")
    parts = []
    for j, sha in enumerate(plan["shards"]):
        dest = out / f"{j:03}.npz"
        if not dest.exists():
            path = root / "card-data-0" / dest.name
            features = root / "siblings-38" / dest.name
            if digest(path) != sha or digest(features) != plan["features"][j]:
                raise ValueError("altered shard")
            with np.load(path, allow_pickle=False) as packed, np.load(
                features, allow_pickle=False
            ) as f:
                hashes = json.loads(str(packed["meta"]))["hashes"]
                lookup = boundary_index(packed, f)
                rows = []
                for k, h in zip(range(8 * j, 8 * j + 8), hashes, strict=True):
                    p = root / "card-games-0" / f"{k:04}.json.gz"
                    if digest(p) != h:
                        raise ValueError("changed root file")
                    job = schedule[k]
                    for g, seed in zip(read(p), job["seeds"], strict=True):
                        check_game(g, job, seed)
                        rows.extend(gather(g, lookup))
                d = {
                    k: np.asarray(c)
                    for k, c in zip(
                        ("deal", "turn", "seat", "y", "idx"), zip(*rows), strict=True
                    )
                }
                idx = d.pop("idx")
                if (
                    any(
                        not np.array_equal(d[k], f["root_" + k])
                        for k in ("deal", "seat", "turn")
                    )
                    or not np.array_equal(d["y"][:, 1] - d["y"][:, 0], f["outcome"])
                    or not np.array_equal(
                        idx[:, :, [0, 2], 0].transpose(0, 2, 1), f["queries"]
                    )
                ):
                    raise ValueError("different original decision")
                d["x"], d["end"] = encode(f["x"], idx, d["y"], guide, joint)
                d["group"] = np.asarray([mapping[seed][1] for seed in d["deal"]])
                tmp = dest.with_suffix(".tmp.npz")
                np.savez(tmp, **d)
                tmp.replace(dest)
        with np.load(dest, allow_pickle=False) as f:
            if any(mapping[seed][0] != j for seed in f["deal"]):
                raise ValueError("wrong training group")
            parts.append(
                dict(
                    sha=digest(dest),
                    count=len(f["x"]),
                    live=(~f["end"].any(1)).sum(0).tolist(),
                )
            )
        print(j, parts[-1]["count"], parts[-1]["live"], flush=True)
    result = dict(
        settings=digest(out / "settings.json"),
        parts=parts,
        decisions=sum(r["count"] for r in parts),
    )
    (out / "result.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    build(**vars(p.parse_args()))
