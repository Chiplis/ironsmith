"""Build compact training shards of same-seat transitions and paired actions."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import time

import numpy as np

from jepa_deltas import check_game, jobs, source
from jepa_features import digest
from jepa_worlds import manifest, read

# State ids are local to a shard. An action is the absolute Cantrip option
# token, or -1 for a turn boundary, which has no decision to supervise.
EXAMPLE = np.dtype(
    [
        ("state", "i4"),
        ("action", "i2"),
        ("base", "i2"),
        ("future", "i4", 2),
        ("reference", "i4", 2),
        ("winner", "f4"),
        ("teacher", "f4"),
        ("seat", "u1"),
        ("turn", "u2"),
        ("fold", "u1"),
        ("deal", "i4"),
    ]
)


def outcome(end, seat):
    return 0.5 if end["winner"] is None else float(end["winner"] == seat)


class Pack:
    def __init__(self):
        self.states = {}
        self.seats = {}
        self.examples = []
        self.counts = Counter()

    def intern(self, payload, seat):
        raw = bytes.fromhex(payload)
        v, t, n, start, k, cap = raw[:6]
        bits = int.from_bytes(raw[6 : 6 + (k + 7) // 8], "little")
        if (
            v != 4
            or t not in (32, 64, 128)
            or cap
            or not 0 < k <= n <= t
            or start + k != n
            or bits != (1 << k) - 1
        ):
            raise ValueError("corrupted Cantrip position")
        idx = self.states.setdefault(raw, len(self.states))
        if seat not in (0, 1) or self.seats.setdefault(idx, seat) != seat:
            raise ValueError("position has inconsistent acting seat")
        return idx, start

    def game(self, g, fold):
        if "error" in g["end"]:
            return
        seen = set()
        roots = {}
        for line in (g, *g["branches"]):
            if "error" in line["end"]:
                continue
            boundary = {
                (seat, b["turn"]): self.intern(payload, seat)[0]
                for b in line["turns"]
                for seat, payload in enumerate(b["x"])
            }

            # The two targets are the next turn boundary and one round later.
            # No opponent observation is substituted if a game ends early.
            def targets(seat, turn):
                return tuple(boundary.get((seat, turn + d), -1) for d in (1, 3))

            def emit(state, seat, turn, action=-1, base=-1, ref=(-1, -1)):
                future = targets(seat, turn)
                win = outcome(line["end"], seat)
                original = win if action == base else outcome(g["end"], seat)
                key = (state, action, base, future, ref, win, original, seat, turn)
                self.counts["visits"] += 1
                if key in seen:
                    return
                seen.add(key)
                self.examples.append((*key, fold, g["seed"]))
                self.counts["examples"] += 1
                self.counts["boundaries" if action < 0 else "decisions"] += 1
                if base != action:
                    self.counts["pairs"] += 1
                    self.counts["changed_winner"] += int(original != win)
                self.counts["near"] += int(future[0] >= 0)
                self.counts["far"] += int(future[1] >= 0)

            for (seat, t), state in boundary.items():
                emit(state, seat, t)
            ordinal = Counter()
            for i, row in enumerate(line["rows"]):
                seat, t = row["actor"], row["turn"]
                state, start = self.intern(row["x"], seat)
                base = start + row["base"]
                if line is g:
                    roots[t, ordinal[t]] = (state, seat, base, targets(seat, t))
                    ordinal[t] += 1
                if line is not g and i == 0:
                    ref_state, ref_seat, ref_base, ref = roots[t, line["index"]]
                    if (ref_state, ref_seat, ref_base) != (state, seat, base):
                        raise ValueError("different observations in a pair")
                    emit(state, seat, t, start + line["other"], base, ref)
                else:
                    emit(state, seat, t, base, base)

    def write(self, path, hashes):
        blob = b"".join(self.states)
        lengths = np.fromiter(map(len, self.states), np.int64)
        offsets = np.cumsum(np.r_[0, lengths])
        ids = np.array(
            [hashlib.blake2b(x, digest_size=16).digest() for x in self.states],
            dtype="V16",
        )
        self.counts["states"] = len(ids)
        meta = json.dumps(dict(counts=self.counts, hashes=hashes))
        tmp = path.with_suffix(".tmp.npz")
        np.savez(
            tmp,
            blob=np.frombuffer(blob, np.uint8),
            offsets=offsets,
            ids=ids,
            examples=np.array(self.examples, dtype=EXAMPLE),
            meta=meta,
        )
        tmp.replace(path)


def compile_shards(root, batch, wait=False, limit=0):
    incoming = root / f"card-games-{batch}"
    folder = root / f"card-data-{batch}"
    cfg = json.loads((incoming / "settings.json").read_text())
    if cfg != source(root, batch):
        raise ValueError("changed training source")
    manifest(
        folder, dict(source=digest(incoming / "settings.json"), packer=digest(__file__))
    )
    plan = jobs(batch)
    if len(plan) % 8:
        raise ValueError("unbalanced training schedule")
    totals = Counter()
    ids = []
    schedule = []
    for start in range(0, limit or len(plan), 8):
        dest = folder / f"{start//8:03}.npz"
        raw = [incoming / f"{j:04}.json.gz" for j in range(start, start + 8)]
        while wait and not all(p.exists() for p in raw):
            time.sleep(20)
        hashes = [digest(p) for p in raw]
        if not dest.exists():
            pack = Pack()
            for i, p in enumerate(raw, start):
                job = plan[i]
                for g, seed in zip(read(p), job["seeds"], strict=True):
                    check_game(g, job, seed)
                    pack.game(g, job["fold"])
            pack.write(dest, hashes)
            del pack
        with np.load(dest, allow_pickle=False) as f:
            meta = json.loads(str(f["meta"]))
            if hashes != meta["hashes"]:
                raise ValueError("different games in shard")
            ids.append(f["ids"])
            totals.update(meta["counts"])
        schedule.append(digest(dest))
        if start % 40 == 0:
            print(start + 8, dict(totals), flush=True)
    totals["distinct"] = len(np.unique(np.concatenate(ids)))
    print("total", dict(totals), flush=True)
    if not limit:
        (folder / "result.json").write_text(
            json.dumps(dict(counts=totals, shards=schedule), indent=2) + "\n"
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--batch", type=int, default=0)
    p.add_argument("--wait", action="store_true")
    p.add_argument("--limit", type=int, default=0)
    compile_shards(**vars(p.parse_args()))
