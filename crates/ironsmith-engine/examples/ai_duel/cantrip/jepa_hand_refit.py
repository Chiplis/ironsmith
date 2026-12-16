"""Refit the fixed four-view sampler away from the decision panel, both directions."""

from pathlib import Path
import json, sys
import numpy as np
import torch
from jepa_boundaries import schedule
from jepa_features import digest
from jepa_frontier import check, load
from jepa_race import assets
from jepa_worlds import manifest
from jepa_hand_fit import Data, train, restore, setup, SEED, EPOCHS, BATCH
from jepa_hand_sampler import align, STEPS
from jepa_hand_data import MAX


def key(job):
    return tuple(sorted(job["pair"]))


def split(jobs):
    train = {key(j) for j in jobs[:192]}
    check_set = {key(j) for j in jobs[192:304]}
    rest = {key(j) for j in jobs[304:396]}
    check(
        (len(train), len(check_set), len(rest), len(train | check_set | rest))
        == (192, 112, 92, 396),
        "overlapping matchups",
    )
    return np.array([i for i, j in enumerate(jobs) if key(j) in train]), check_set


class Training(Data):
    def __init__(self, a, report, selected):
        z = np.load(a / "hand-data/data.npz")
        available = z["meta"]
        self.meta = available[np.isin(available[:, 0], selected)].copy()
        count = self.meta[:, 6]
        offset = count.cumsum() - count
        idx = np.arange(count.sum()) + np.repeat(self.meta[:, 5] - offset, count)
        self.meta[:, 5] = offset
        self.names = z["names"][idx]
        self.x = torch.from_numpy(np.pad(z["x"][idx].astype("f"), ((1, 0), (0, 0))))
        self.links = torch.from_numpy(align(self.meta, self.names))
        self.width = report["width"]
        self.copies = torch.from_numpy(z["copies"][idx].astype("f"))
        h = z["hidden"][idx].astype(int)
        self.hidden = torch.from_numpy(h.astype("f"))
        self.ids = {0: np.flatnonzero(self.meta[:, -1])}
        self.take = np.zeros((len(self.meta), MAX), dtype=np.int64)
        for i in self.ids[0]:
            start, k = self.meta[i, 5:7]
            actual = np.repeat(np.arange(k), h[start : start + k])
            check(1 <= len(actual) <= MAX, "bad hand")
            self.take[i, : len(actual)] = actual + 1


def refit(a, register):
    torch.set_num_threads(1)
    base, report = setup(a)
    jobs = schedule(4)
    check(jobs == load(a / "boundaries/settings.json")["jobs"], "jobs changed")
    chosen, held = split(jobs)
    panel = load(a / "resample-panel/deals/settings.json")["cases"]
    check(
        len(panel) == 123 and all(key(j) in held for j in panel),
        "wrong intervention pool",
    )
    d = Training(a, report, chosen)
    seeds = {s for i in chosen for s in jobs[i]["seeds"]}
    check(
        len(d.ids[0]) == 20834
        and set(d.meta[:, 2]).issubset(seeds)
        and not seeds & {j["seed"] for j in panel},
        "exposed test deal",
    )
    out = a / "hand-refit"
    manifest(
        out,
        dict(
            original=digest(base / "settings.json"),
            data=digest(a / "hand-data/result.json"),
            program=digest(__file__),
            assets=assets(),
            inputs=digest(a / "resample-panel/deals/settings.json"),
            jobs=sorted(set(d.meta[:, 0].tolist())),
            count=len(d.ids[0]),
            candidate_rows=len(d.names),
            sampler="history",
            steps=STEPS,
            epochs=EPOCHS,
            batch=BATCH,
            seed=SEED,
            split="Only hands in the original fitting matchups in shards 0 to 23 and their reverse seats. Exclude mixed folds, check pairs 24 to 37 and all later matchups.",
            decision="Switch with four-turn history sampler versus switch with uniform, same 201 nonzero probes over 2388 training interventions. Net rescues, 110-group paired bootstrap. Other depth policies secondary. No fitting on these probes or joining outcomes before both arms finish.",
        ),
    )
    print("Refit", len(d.ids[0]), len(d.names), len(set(d.meta[:, 2])), flush=True)
    if register:
        return
    p = out / "history.pt"
    if not p.exists():
        train(d, "history", out)
    sig = digest(out / "settings.json")
    net = restore(p, "history", sig)
    info = dict(
        settings=sig,
        weights=digest(p),
        parameters=sum(t.numel() for t in net.parameters()),
    )
    (out / "result.json").write_text(json.dumps(info, indent=2) + "\n")


if __name__ == "__main__":
    refit(Path(sys.argv[1]), "--register-only" in sys.argv)
