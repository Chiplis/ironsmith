"""Generate supervised full-game trajectories from the frozen IronSmith policy."""

import gzip, json, subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

pairs = [
    (27, 79),
    (48, 52),
    (64, 71),
    (56, 62),
    (35, 39),
    (43, 44),
    (27, 31),
    (3, 52),
    (68, 64),
    (58, 56),
    (32, 35),
    (40, 47),
    (72, 79),
    (51, 53),
    (16, 64),
    (59, 63),
    (36, 39),
    (43, 47),
    (27, 28),
    (4, 50),
    (64, 65),
    (11, 62),
    (35, 36),
    (44, 47),
]


def work(job):
    i, (a, b) = job
    f = Path("teacher") / f"{i:02}.json.gz"
    if f.exists():
        return
    seeds = [124000000 + i * 100 + j for j in range(6)]
    with subprocess.Popen(
        ["./actor", "collect", "train.json", str(a), str(b), "v115.json", "names.json"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as child:
        rows = []
        for seed in seeds:
            print(seed, file=child.stdin, flush=True)
            raw = child.stdout.readline()
            if not raw:
                raise ValueError((i, child.wait()))
            g = json.loads(raw)
            assert g["seed"] == seed and g["pair"] == [a, b]
            rows.append(g)
        child.stdin.close()
        assert child.wait() == 0
    with gzip.open(f, "wt", compresslevel=2) as stream:
        json.dump(rows, stream, separators=(",", ":"))
    print(
        i,
        sum(len(r["rows"]) for r in rows),
        sum(r["error"] is not None for r in rows),
        flush=True,
    )


if __name__ == "__main__":
    Path("teacher").mkdir(exist_ok=True)
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(work, enumerate(pairs)))
