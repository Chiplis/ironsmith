"""Value paired London mulligan choices on replacement hidden cards."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
import numpy as np
import torch

from jepa_campaign import settings, score
from jepa_features import digest
from jepa_intervene import MODE
from jepa_position import Rater
from jepa_worlds import Host, manifest, read, save


def choose(info, forecast, rater, horizon=6, samples=6):
    if (
        set(info) != {"actor", "hand", "redraw"}
        or len(info["hand"]) != 7
        or info["actor"] not in (0, 1)
    ):
        raise ValueError("invalid opener")
    seat = info["actor"]
    key = json.dumps([seat, sorted(info["hand"])])
    rng = random.Random("london-v1:" + key)
    record = dict(**info, decision=info["redraw"], trials=[])
    diffs = []
    for _ in range(samples):
        salt = rng.getrandbits(56)
        states = forecast(salt, horizon)
        if isinstance(states, dict):
            record["trials"].append(dict(salt=salt, error=states["error"]))
            continue
        if len(states) != 2:
            raise ValueError("missing branch")
        v = rater.values(states, seat)
        diffs.append(float(v[int(not info["redraw"])] - v[int(info["redraw"])]))
        record["trials"].append(dict(salt=salt, values=v.tolist()))
        if len(diffs) == 3 and np.mean(diffs) < -0.04:
            break
    if len(diffs) >= 4:
        delta = float(np.mean(diffs))
        stderr = float(np.std(diffs, ddof=1) / np.sqrt(len(diffs)))
        record.update(delta=delta, stderr=stderr)
        if delta > max(0.055, stderr) and sum(d > 0 for d in diffs) > len(diffs) / 2:
            record["decision"] = not info["redraw"]
    return record


def finish(host, seed, seat, redraw):
    row = host.ask("start_opening", seed, seat, redraw)
    index = 0
    while "x" in row:
        if index >= 1800:
            return dict(error="prompt cap")
        row = host.ask("play" if index else "finish", row["base"])
        index += 1
    return row


def run(root, split, out, workers):
    torch.set_num_threads(1)
    actor = root / "actor-open"
    cfg = settings(split)
    folder = root / ("dev" if split == "development" else split)
    if cfg != json.loads((folder / "settings.json").read_text()):
        raise ValueError("changed game set")
    manifest(
        out,
        dict(
            actor=digest(actor),
            position=digest(root / "position.pt"),
            schedule=digest(folder / "settings.json"),
            code=digest(__file__),
        ),
    )
    rater = Rater(root / "position.pt")

    def trial(j):
        i, seat = divmod(j, 2)
        g = cfg["games"][i]
        ref = read(folder / f"{i:03}.json.gz")
        if ref["game"] != g:
            raise ValueError("wrong game")
        dest = out / f"{i:03}-{seat}.json.gz"
        seed = g["seed"]
        if not dest.exists():
            h = Host(g["file"], g["pair"], "115", MODE, actor=actor)
            try:
                info = h.ask("opening", seed, seat)
                probe = choose(
                    info, lambda s, t: h.ask("opening_sample", seed, seat, s, t), rater
                )
                if probe["decision"] != info["redraw"]:
                    end = finish(h, seed, seat, probe["decision"])
                else:
                    end = ref["end"]
                save(dest, dict(seed=seed, seat=seat, probe=probe, end=end))
            finally:
                h.close()
        d = read(dest)
        if (d["seed"], d["seat"]) != (seed, seat):
            raise ValueError("wrong opening")
        probe = d["probe"]
        changed = probe["decision"] != probe["redraw"]
        end = d["end"]
        gain = None
        if "winner" in end and "winner" in ref["end"]:
            gain = int(end["winner"] == seat) - int(ref["end"]["winner"] == seat)
        print(
            i,
            seat,
            len(probe["trials"]),
            changed,
            gain,
            end.get("error", "ok"),
            flush=True,
        )
        return dict(
            seat=seat,
            seed=seed,
            winner=end.get("winner"),
            error=end.get("error"),
            changed=changed,
            gain=gain,
        )

    with ThreadPoolExecutor(workers) as pool:
        rows = list(pool.map(trial, range(2 * len(cfg["games"]))))
    report = score(rows)
    report.update(
        changes=sum(r["changed"] for r in rows),
        help=sum(r["gain"] == 1 for r in rows),
        harm=sum(r["gain"] == -1 for r in rows),
    )
    (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument(
        "--split", choices=("development", "validation"), default="development"
    )
    run(**vars(p.parse_args()))
