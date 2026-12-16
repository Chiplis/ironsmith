"""Bind each nonzero counterfactual to one native v115 prompt on training decks."""

from pathlib import Path
import sys, json, random
import numpy as np
from jepa_advantage import points
from jepa_breadth import options
from jepa_deltas import check_game, jobs, menu
from jepa_features import digest
from jepa_frontier import check, load
from jepa_long_paths import SPLIT, LIMIT
from jepa_worlds import fingerprint, manifest, read


def locate(game, b):
    t = b["turn"]
    index = [i for i, r in enumerate(game["rows"]) if r["turn"] == t][b["index"]]
    r = game["rows"][index]
    check(
        r == b["rows"][0]
        and r["base"] == b["base"]
        and r["actor"] == b["seat"]
        and 0 <= b["other"] < menu(r)
        and b["base"] != b["other"],
        "illegal recorded move",
    )
    return index, r


def build(a):
    dest = a / "resample-panel"
    study = load(a / "triage/result.json")
    breadth = load(a / "breadth/result.json")
    paths = load(a / "paths-38/settings.json")
    sources = paths["shards"]
    check(
        len(sources) == LIMIT == 38
        and paths["split"] == SPLIT == 24
        and digest(a / "paths-38/settings.json")
        == load(a / "breadth/settings.json")["inputs"],
        "changed split",
    )
    check(
        study["data"] == digest(a / "breadth/result.json")
        and breadth["data"] == digest(a / "breadth/moves.npz")
        and study["predictions"] == digest(a / "triage/predictions.npz"),
        "changed training study",
    )
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as d:
        y = d["y"]
        idx = {
            tuple(map(int, key)): i
            for i, key in enumerate(zip(d["deal"], d["turn"], d["seat"], strict=True))
        }
        check(
            len(idx) == len(y) == study["decisions"] and np.isin(y, [-1, 0, 1]).all(),
            "ambiguous key",
        )
    with np.load(a / "breadth/moves.npz", allow_pickle=False) as d:
        kind = d["kind"][breadth["train"] :]
        allowed = d["admitted"][breadth["train"] :]
    manifest(
        dest,
        dict(
            source=digest(a / "triage/result.json"),
            shards=sources[SPLIT:],
            names={f: digest(f) for f in ("train.json", "v115.json", "names.json")},
            code={
                k: digest(Path(__file__).with_name(k))
                for k in (
                    "jepa_breadth.py",
                    "jepa_resample_panel.py",
                    "jepa_deltas.py",
                    "jepa_boundaries.py",
                    "jepa_worlds.py",
                )
            },
            selection="Include every intervention with nonzero terminal win difference in the existing training check. Zero differences cannot affect net rescues. Never select on model scores. Labels stay outside the paired searches.",
            order=67113,
        ),
    )
    schedule = jobs(0)
    result = []
    for j in range(SPLIT, LIMIT):
        file = a / "card-data-0" / f"{j:03}.npz"
        check(digest(file) == sources[j], "changed raw archive")
        with np.load(file, allow_pickle=False) as d:
            hashes = json.loads(str(d["meta"]))["hashes"]
        for k, h in zip(range(8 * j, 8 * j + 8), hashes, strict=True):
            path = a / "card-games-0" / f"{k:04}.json.gz"
            check(digest(path) == h, "changed teacher")
            job = schedule[k]
            for n, (game, seed) in enumerate(
                zip(read(path), job["seeds"], strict=True)
            ):
                check_game(game, job, seed)
                probes = []
                for b in game["branches"]:
                    if "winner" not in b["end"]:
                        continue
                    s, t = b["seat"], b["turn"]
                    i = idx.pop((seed, t, s))
                    check(
                        y[i]
                        == points(b["end"]["winner"], s)
                        - points(game["end"]["winner"], s),
                        "changed label",
                    )
                    if not y[i]:
                        continue
                    offset, row = locate(game, b)
                    primary, role, extras, broad = options(row)
                    alt = b["other"]
                    tag = (
                        "resources"
                        if alt in primary
                        else role if alt in extras else "other"
                    )
                    check(
                        tag == kind[i] and allowed[i] == (alt in broad), "changed menu"
                    )
                    probes.append(
                        dict(
                            id=i,
                            index=offset,
                            seat=s,
                            turn=t,
                            obs=fingerprint(row),
                            ask=row["ask"],
                            choices=[b["base"], alt],
                            primary=tag == "resources",
                            broad=bool(allowed[i]),
                        )
                    )
                if probes:
                    result.append(
                        dict(
                            file=k,
                            sha=h,
                            position=n,
                            seed=seed,
                            pair=job["pair"],
                            format=job["format"],
                            queries=sorted(probes, key=lambda q: q["index"]),
                        )
                    )
        print(j, len(result), flush=True)
    check(
        not idx
        and sorted(q["id"] for r in result for q in r["queries"])
        == np.flatnonzero(y).tolist(),
        "incomplete set",
    )
    random.Random(67113).shuffle(result)
    manifest(dest / "deals", dict(input=digest(dest / "settings.json"), cases=result))
    output = dict(
        program=digest(dest / "settings.json"),
        deals=len(result),
        requests=int(np.count_nonzero(y)),
        positions=len(y),
        positive=int((y > 0).sum()),
        negative=int((y < 0).sum()),
        schedule=digest(dest / "deals/settings.json"),
    )
    (dest / "result.tmp").write_text(json.dumps(output, indent=2) + "\n")
    (dest / "result.tmp").replace(dest / "result.json")
    print(output)


if __name__ == "__main__":
    build(Path(sys.argv[1]))
