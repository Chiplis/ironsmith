"""Fit a card identity correction away from all intervention matchups."""

from pathlib import Path
import sys
import torch
import numpy as np
from jepa_boundaries import schedule
from jepa_features import digest
from jepa_frontier import load, check
from jepa_hand_fit import setup
from jepa_hand_game import prior
from jepa_hand_refit import split, key, Training
from jepa_hand_text import prepare, fit, RIDGE, STEPS
from jepa_worlds import manifest

OUT = "hand-transfer"
CASES = "resample-panel/deals/settings.json"


def panel(cases, jobs):
    chosen, held = split(jobs)
    by_seed = {s for i in chosen for s in jobs[i]["seeds"]}
    check(
        len(cases) == 123
        and len(set(c["seed"] for c in cases)) == 123
        and len(set(map(key, cases))) == 74
        and sum(len(c["queries"]) for c in cases) == 201,
        "different panel",
    )
    for c in cases:
        i = c["file"]
        check(
            192 <= i < 304 and key(c) in held and c["seed"] not in by_seed,
            "exposed matchup",
        )
        j = jobs[i]
        check(
            j["pair"] == c["pair"]
            and j["format"] == c["format"]
            and 0 <= c["position"] < len(j["seeds"])
            and c["seed"] == j["seeds"][c["position"]],
            "unaligned deal",
        )
    return chosen


def plan(a):
    cases = load(a / CASES)["cases"]
    jobs = schedule(4)
    check(jobs == load(a / "boundaries/settings.json")["jobs"], "other schedule")
    chosen = panel(cases, jobs)
    b, report = setup(a)
    config = load(a / "hand-refit/settings.json")
    check(
        config["data"] == digest(a / "hand-data/result.json")
        and config["original"] == digest(b / "settings.json")
        and config["inputs"] == digest(a / CASES),
        "other refit",
    )
    teacher = prior(a, load(a / "hand-dev/settings.json")["cfg"])
    names = [
        "hand-refit/history.pt",
        "hand-refit/result.json",
        "hand-refit/settings.json",
        "hand-data/result.json",
        CASES,
        "hand-dev/settings.json",
        "boundaries/settings.json",
        "hand-text/result.json",
        "hand-text/audit.json",
        "hand-text/scores.npz",
    ]
    paths = sorted({f"boundaries/{c['file']:04}.json.gz" for c in cases})
    names += paths
    code = [
        "v109/jepa_hand_text.py",
        "v111/jepa_hand_text_live.py",
        "v81/jepa_hand_game.py",
        "v81/jepa_hand_refit.py",
        "v81/jepa_hand_player.py",
        "v78/jepa_hand_fit.py",
        "v78/jepa_hand_sampler.py",
        "v78/jepa_hand_data.py",
        "v78/jepa_hand_context.py",
    ]
    out = a / OUT
    manifest(
        out,
        dict(
            method="name",
            primary="whole-hand log probability, all scorable turns, grouped by unordered matchup",
            secondary="one boundary per queried seat and turn, no substitute on missing turns",
            groups=74,
            deals=123,
            slots=201,
            fit=20834,
            steps=STEPS,
            ridge=RIDGE,
            program=digest(__file__),
            inputs={k: digest(a / k) for k in names + code},
        ),
    )
    return teacher, chosen, report, config


def train(a):
    torch.set_num_threads(1)
    teacher, chosen, report, cfg = plan(a)
    out = a / OUT
    path = out / "lookup.pt"
    check(not path.exists(), "fit already exists")
    d = Training(a, report, chosen)
    ids = d.ids[0]
    jobs = sorted(set(d.meta[:, 0].tolist()))
    check(
        jobs == cfg["jobs"]
        and len(ids) == cfg["count"] == 20834
        and len(d.names) == cfg["candidate_rows"],
        "training sample",
    )
    data = list(prepare(d, teacher.net, ids))
    size = len(teacher.names)
    seen = torch.cat([item[2] for item in data]).unique()
    print("prepared", len(ids), len(seen), flush=True)
    lookup, stats = fit(data, None, size)
    mask = torch.ones(size, dtype=torch.bool)
    mask[seen] = False
    check(
        mask[0] and not lookup[mask].count_nonzero() and torch.isfinite(lookup).all(),
        "identity leakage",
    )
    program = digest(out / "settings.json")
    tmp = path.with_suffix(".tmp")
    torch.save(dict(plan=program, lookup=lookup, seen=seen), tmp)
    tmp.replace(path)
    manifest(
        out / "freeze",
        dict(plan=program, weights=digest(path), seen=len(seen), stats=stats),
    )
    print(stats)


if __name__ == "__main__":
    train(Path(sys.argv[1]))
