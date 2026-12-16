"""Extract both perspectives of matched training futures, preserving branch identity."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch

from jepa_advantage import points
from jepa_card_train import files
from jepa_deltas import check_game, jobs
from jepa_dual import DualRater
from jepa_features import digest, unpack
from jepa_position import Rater
from jepa_race import RaceRater, assets
from jepa_worlds import manifest, read


def evidence(root):
    return {key: digest(root / (key + ".pt")) for key in ("position", "race", "dual")}


class Views:
    """Own and opposing logits, then logits of the antisymmetric networks."""

    def __init__(self, root):
        self.position = Rater(root / "position.pt")
        self.race = RaceRater(root / "race.pt")
        self.dual = DualRater(root / "dual.pt")

    @torch.inference_mode()
    def encode(self, raw, seats):
        if not len(seats) or len(raw) != 2 * len(seats):
            raise ValueError("unpaired positions")
        perspective = unpack(raw)["nums"][:, 1:3, 18].argmax(1).reshape(-1, 2)
        if not np.array_equal(
            perspective, np.column_stack([seats, 1 - np.array(seats)])
        ):
            raise ValueError("misaligned perspective")
        x = torch.from_numpy(self.position.transform(raw))
        r = torch.from_numpy(self.race.transform(raw))
        logits = [m(x) for m in self.position.nets] + [m(r) for m in self.race.nets]
        both = torch.stack(logits, 1).reshape(len(seats), 2, 7)
        joint = torch.stack(
            [m(x.reshape(len(seats), 2, -1)) for m in self.dual.nets], 1
        )
        out = torch.cat((both[:, 0], -both[:, 1], joint), 1)
        if not out.isfinite().all() or out.shape != (len(seats), 18):
            raise ValueError("unexpected evaluator output")
        return out.numpy()


def matched(game):
    if "winner" not in game["end"]:
        return
    baseline = {t["turn"]: t["x"] for t in game["turns"]}
    for branch in game["branches"]:
        if "winner" not in branch["end"]:
            continue
        seat = branch["seat"]
        y = [points(p["end"]["winner"], seat) for p in (game, branch)]
        for row in branch["turns"]:
            turn = row["turn"]
            depth = turn - branch["turn"]
            if depth not in (1, 3) or turn not in baseline:
                continue
            # A deduplicated single-seat example need not have a unique
            # opposing hand. Read both seats from the same original row.
            raw = [
                bytes.fromhex(pair[s])
                for pair in (baseline[turn], row["x"])
                for s in (seat, 1 - seat)
            ]
            yield game["seed"], branch["turn"], seat, depth, y, raw


def extract(root, limit=38):
    if not 1 <= limit <= 38:
        raise ValueError("requires unreserved training shards")
    torch.set_num_threads(1)
    dst = root / f"views-{limit}"
    paths = files(root, 1, limit)
    schedule = jobs(0)
    meta = dict(
        schema=1,
        encoder=digest(__file__),
        assets=assets(),
        models=evidence(root),
        shards=[sha for _, sha in paths],
    )
    manifest(dst, meta)
    encoder = Views(root)
    counts, hashes = 0, []
    for j, (path, _) in enumerate(paths):
        dest = dst / f"{j:03}.npz"
        if not dest.exists():
            with np.load(path, allow_pickle=False) as f:
                expected = json.loads(str(f["meta"]))["hashes"]
            rows = []
            for k, sha in zip(range(j * 8, j * 8 + 8), expected, strict=True):
                p = root / "card-games-0" / f"{k:04}.json.gz"
                if digest(p) != sha:
                    raise ValueError("different source deal")
                job = schedule[k]
                for g, seed in zip(read(p), job["seeds"], strict=True):
                    check_game(g, job, seed)
                    rows.extend(matched(g))
            if not rows:
                raise ValueError("no matched games")
            seed, turn, seat, depth, y, raw = zip(*rows)
            x = []
            for i in range(0, len(rows), 48):
                flat = [b for group in raw[i : i + 48] for b in group]
                x.append(encoder.encode(flat, np.repeat(seat[i : i + 48], 2)))
            tmp = dest.with_suffix(".tmp.npz")
            np.savez(
                tmp,
                deal=seed,
                turn=turn,
                seat=seat,
                depth=depth,
                y=y,
                x=np.concatenate(x).reshape(len(rows), 2, 18),
            )
            tmp.replace(dest)
        with np.load(dest, allow_pickle=False) as f:
            counts += len(f["deal"])
        hashes.append(digest(dest))
        print(j + 1, counts, flush=True)
    report = dict(settings=digest(dst / "settings.json"), pairs=counts, hashes=hashes)
    (dst / "result.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--limit", type=int, default=38)
    extract(**vars(parser.parse_args()))
