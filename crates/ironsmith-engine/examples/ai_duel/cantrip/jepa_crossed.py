"""Generate fresh-world fitting examples without fitting on the 201 check interventions."""

from pathlib import Path
import json, random, sys
import torch
import numpy as np
from jepa_advantage import points
from jepa_boundaries import schedule
from jepa_breadth import options
from jepa_deltas import check_game
from jepa_features import digest
from jepa_frontier import check, load
from jepa_resample_panel import locate
from jepa_resample_run import process, audit
from jepa_repeat_panel import register, collect, check_case
from jepa_views import Views
from jepa_worlds import read, manifest, save, fingerprint

HERE = Path(__file__).resolve().parent
COUNT = 4215
SHARDS = 24
N = 317
SOURCE = (
    "jepa_crossed.py",
    "jepa_resample_run.py",
    "jepa_repeat_panel.py",
    "jepa_resample_panel.py",
    "jepa_resample.py",
    "jepa_repeat.py",
    "jepa_stopping.py",
    "jepa_path_player.py",
    "jepa_extension_player.py",
    "jepa_wide_duels.py",
    "jepa_breadth.py",
    "test_jepa_crossed.py",
)


def clean(cases, panels):
    train = set()
    seen = set()
    ids = set()
    for case in cases:
        check(
            0 <= case["file"] < SHARDS * 8
            and case["seed"] not in seen
            and case["queries"],
            "unexpected training deal",
        )
        seen.add(case["seed"])
        train.add(tuple(sorted(case["pair"])))
        last = -1
        for q in case["queries"]:
            check(
                set(q)
                == {
                    "id",
                    "index",
                    "seat",
                    "turn",
                    "obs",
                    "ask",
                    "choices",
                    "primary",
                    "broad",
                }
                and last < q["index"]
                and q["id"] not in ids
                and 0 <= q["id"] < COUNT,
                "invalid or privileged query",
            )
            last = q["index"]
            ids.add(q["id"])
    check(
        not seen.intersection(g["seed"] for g in panels)
        and not train.intersection(tuple(sorted(g["pair"])) for g in panels),
        "shared deal or matchup",
    )
    return len(ids)


def build(a, plan):
    cfg = load(a / "paths-38/settings.json")
    check(
        cfg["split"] == SHARDS
        and len(cfg["shards"]) == 38
        and digest(a / "paths-38/settings.json")
        == load(a / "breadth/settings.json")["inputs"],
        "changed shard split",
    )
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as archive:
        d = {
            k: archive[k][:COUNT]
            for k in ("deal", "turn", "seat", "y", "admitted", "kind")
        }
    y = d["y"][:, 1] - d["y"][:, 0]
    check(
        np.isin(y, [-1, 0, 1]).all() and len(y) == COUNT and np.count_nonzero(y) == N,
        "changed fitting labels",
    )
    idx = {
        tuple(map(int, key)): i
        for i, key in enumerate(zip(d["deal"], d["turn"], d["seat"], strict=True))
    }
    check(len(idx) == COUNT, "duplicate observation")
    jobs = schedule(4)
    held = {tuple(sorted(g["pair"])) for g in jobs[192:396]}
    check(not held & {tuple(sorted(g["pair"])) for g in jobs[:192]}, "matching overlap")
    cases = []
    for j in range(SHARDS):
        f = a / "card-data-0" / f"{j:03}.npz"
        check(digest(f) == cfg["shards"][j], "different sample")
        with np.load(f, allow_pickle=False) as shard:
            hashes = json.loads(str(shard["meta"]))["hashes"]
        for k, sha in zip(range(j * 8, j * 8 + 8), hashes, strict=True):
            path = a / "card-games-0" / f"{k:04}.json.gz"
            check(digest(path) == sha, "teacher changed")
            job = jobs[k]
            for n, (game, seed) in enumerate(
                zip(read(path), job["seeds"], strict=True)
            ):
                check_game(game, job, seed)
                probes = []
                for b in game["branches"]:
                    if "winner" not in b["end"]:
                        continue
                    seat, t = b["seat"], b["turn"]
                    i = idx.pop((seed, t, seat))
                    check(
                        y[i]
                        == points(b["end"]["winner"], seat)
                        - points(game["end"]["winner"], seat),
                        "wrong sign",
                    )
                    if not y[i]:
                        continue
                    offset, row = locate(game, b)
                    alt = b["other"]
                    main, role, extras, broad = options(row)
                    tag = (
                        "resources"
                        if alt in main
                        else role if alt in extras else "other"
                    )
                    check(
                        tag == d["kind"][i] and (alt in broad) == d["admitted"][i],
                        "eligibility",
                    )
                    probes.append(
                        dict(
                            id=i,
                            index=offset,
                            seat=seat,
                            turn=t,
                            obs=fingerprint(row),
                            ask=row["ask"],
                            choices=[b["base"], alt],
                            primary=alt in main,
                            broad=alt in broad,
                        )
                    )
                if probes:
                    cases.append(
                        dict(
                            file=k,
                            sha=sha,
                            position=n,
                            seed=seed,
                            pair=job["pair"],
                            format=job["format"],
                            queries=sorted(probes, key=lambda q: q["index"]),
                        )
                    )
    check(
        not idx
        and sorted(q["id"] for c in cases for q in c["queries"])
        == np.flatnonzero(y).tolist(),
        "missing interventions",
    )
    random.Random(82709).shuffle(cases)
    manifest(a / "crossed" / "deals", dict(plan=plan, cases=cases))
    return cases


def setup(a, only):
    out = a / "crossed"
    check(only or (out / "registration.json").is_file(), "register first")
    _, held, params, methods = register(a)
    b = load(a / "breadth/result.json")
    check(
        b["train"] == COUNT and b["data"] == digest(a / "breadth/moves.npz"),
        "wrong labels",
    )
    manifest(
        out,
        dict(
            source={k: digest(HERE / k) for k in SOURCE},
            data=digest(a / "breadth/result.json"),
            shards=digest(a / "paths-38/settings.json"),
            uniform=digest(a / "resample/settings.json"),
            repeat=digest(a / "repeat-panel/settings.json"),
            fit=COUNT,
            nonzero=N,
            split=SHARDS,
            order=82709,
            aim="Train on the direction of a changed winner using only fresh conditioned forecasts and current menu attributes. Each forecast replaces hidden hands and draw orders and has no access to the actual continuation. Terms shared with earlier controls can still come from previously trained evaluators.",
            evaluation="All 317 nonzero comparisons in the first 4215 training decisions. Fit model only here. Check on the separate, previously inspected 2388 interventions with 201 changes from 110 other unordered matchups. All earlier policies remain frozen. No game win rate from interventions.",
            protocol="Reproduce teacher and independent native draw on the first successful query. Use the same pair and salt schedule as the uniform panel and the same supplementary draw protocol for adaptive stopping. Run in one worker. Include the live prefix, actor and supplement CPU time.",
        ),
    )
    plan = digest(out / "settings.json")
    if only:
        cases = build(a, plan)
    else:
        cfg = load(out / "deals/settings.json")
        check(cfg["plan"] == plan, "different plan")
        cases = cfg["cases"]
    check(clean(cases, held) == N, "missing training opportunities")
    r = dict(
        plan=plan,
        cases=digest(out / "deals/settings.json"),
        deals=len(cases),
        probes=N,
        groups=len({tuple(sorted(g["pair"])) for g in cases}),
    )
    path = out / "registration.json"
    if path.exists():
        check(load(path) == r, "changed schedule")
    else:
        path.write_text(json.dumps(r, indent=2) + "\n")
    print(r, flush=True)
    return out, plan, cases, params, methods


def run(a, only):
    torch.set_num_threads(1)
    out, plan, cases, params, methods = setup(a, only)
    if only:
        return
    encoder = Views(a)
    proof = None
    hashes = {}
    total = 0.0
    done = 0
    for i, case in enumerate(cases):
        name = f"{i:03}.json.gz"
        base = out / "base" / name
        extra = out / "extra" / name
        for p in (base, extra):
            p.parent.mkdir(exist_ok=True)
        if not base.exists():
            save(base, process(a, case, plan, encoder, params, proof is None))
        b = read(base)
        audit(case, b, plan, params)
        if b["repeat"]:
            check(proof is None, "extra native check")
            proof = b["repeat"]
        parent = digest(base)
        if not extra.exists():
            save(extra, collect(a, i, case, b, methods, encoder, plan, parent))
        v = read(extra)
        check_case(case, i, b, v, methods, plan, parent)
        hashes[name] = dict(base=parent, extra=digest(extra))
        total += b["seconds_cpu"] + v["add_cpu"]
        done += len(v["results"])
        print(i + 1, len(cases), done, round(total, 2), flush=True)
    check(proof and done == N, "incomplete fit panel")
    report = dict(
        plan=plan,
        registration=digest(out / "registration.json"),
        files=hashes,
        proof=proof,
        cpu=total,
        requests=done,
    )
    (out / "result.tmp").write_text(json.dumps(report, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
