"""Check the opening collector against the original v115 host and recorded first prompts."""

import json, sys, time
from pathlib import Path
import numpy as np
from jepa_features import digest, unpack
from jepa_frontier import check, load
from jepa_worlds import Host, MODE, manifest


def original(a, out, cfg):
    old = load(a / "london/settings.json")
    check(
        digest(a / "actor-open") == old["actor"]
        and cfg["files"]["v115.json"] == digest("v115.json"),
        "teacher changed",
    )
    first = {}
    for i, j in enumerate(cfg["jobs"]):
        first.setdefault(j["format"], i)
    chosen = {}
    for fmt, i in sorted(first.items()):
        job = cfg["jobs"][i]
        f = a / f"sevens/{i:03}.json.gz"
        record = load(f)["record"]
        check(
            job["pair"] == record["pair"] and len(record["games"]) == 8,
            "wrong deal group",
        )
        p = out / (fmt + ".json")
        if not p.exists():
            host = Host("train.json", job["pair"], "115", MODE, actor=a / "actor-open")
            try:
                rows = [
                    [host.ask("opening", seed, s) for s in (0, 1)]
                    for seed in job["seeds"]
                ]
            finally:
                host.close()
            tmp = p.with_suffix(".tmp")
            tmp.write_text(
                json.dumps(
                    dict(source=digest(f), actor=old["actor"], hands=rows), indent=2
                )
                + "\n"
            )
            tmp.replace(p)
        saved = load(p)
        check(
            saved["actor"] == old["actor"] and saved["source"] == digest(f),
            "stale witness",
        )
        for seed, r, row in zip(
            job["seeds"], record["games"], saved["hands"], strict=True
        ):
            check(
                r["seed"] == seed and row == [s["initial"] for s in r["seats"]],
                "native London proposals differ",
            )
        chosen[fmt] = dict(source=digest(f), output=digest(p), index=i)
        print(fmt, i, "matched", flush=True)
    check(len(chosen) == 6, "missing format")
    return chosen


def recorded(a, cfg):
    data = load(a / "paths-38/settings.json")["shards"]
    names = [""] + load(Path("names.json"))
    files = {}
    observations = []
    other = []
    sources = load(a / "sevens/result.json")["files"]
    for i, sha in enumerate(data):
        block = a / f"card-data-0/{i:03}.npz"
        check(digest(block) == sha, "wrong archive")
        with np.load(block, allow_pickle=False) as d:
            hashes = json.loads(str(d["meta"]))["hashes"]
        for j, h in zip(range(i * 8, i * 8 + 8), hashes, strict=True):
            p = a / f"card-games-0/{j:04}.json.gz"
            path = a / f"sevens/{j*2:03}.json.gz"
            check(
                digest(p) == h and digest(path) == sources[path.name],
                "altered prompt or opening",
            )
            files[p.name] = h
            new = load(path)["record"]
            for game, row in zip(load(p), new["games"][:4], strict=True):
                check(
                    game["pair"] == new["pair"] and game["seed"] == row["seed"],
                    "deal changed",
                )
                if not game["rows"]:
                    other.append([j, game["seed"], "no decision"])
                    continue
                r = game["rows"][0]
                if r["turn"] != 1:
                    other.append([j, game["seed"], "later turn"])
                    continue
                observations.append(
                    (
                        game["seed"],
                        r["actor"],
                        bytes.fromhex(r["x"]),
                        [z["kept"] for z in row["seats"]],
                    )
                )
    count = 0
    outcomes = {}
    for i in range(0, len(observations), 64):
        rows = observations[i : i + 64]
        d = unpack([r[2] for r in rows])
        for k, (seed, seat, raw, hands) in enumerate(rows):
            c, n = d["cats"][k], d["nums"][k]
            check(n[1:3, 18].argmax() == seat, "wrong perspective")
            visible = (d["kind"][k] == 3) & (c[:, 0] == 2) & (c[:, 1] == 1)
            hand = sorted(names[h] for h in d["card"][k, visible])
            sizes = (n[1:3, 12] * 8).round().astype(int).tolist()
            if len(hand) != sizes[seat] or "" in hand:
                other.append([i + k, seed, "incomplete encoding"])
                continue
            check(
                hand == hands[seat] and sizes == list(map(len, hands)),
                f"different kept cards on {seed}",
            )
            key = str(len(hand))
            outcomes[key] = outcomes.get(key, 0) + 1
            count += 1
    check(count + len(other) == 1216 and count >= 1100, "missing prompts")
    return dict(checked=count, unavailable=other, counts=outcomes, files=files)


def run(a):
    out = a / "sevens-audit"
    cfg = load(a / "sevens/settings.json")
    manifest(
        out,
        dict(
            program=digest(__file__),
            source=digest(a / "sevens/settings.json"),
            reference=digest(a / "london/settings.json"),
            archive=digest(a / "paths-38/settings.json"),
            selection="First ordered pair per training format. Also compare every complete turn-one initial owner hand on the first 38 uniform shards and both hand sizes.",
        ),
    )
    proof = original(a, out, cfg)
    while not (a / "sevens/result.json").exists():
        time.sleep(20)
    d = recorded(a, cfg)
    result = dict(
        plan=digest(out / "settings.json"),
        source=digest(a / "sevens/result.json"),
        native=proof,
        native_hands=96,
        **d,
    )
    tmp = out / "audit.tmp"
    tmp.write_text(json.dumps(result, indent=2) + "\n")
    tmp.replace(out / "result.json")
    print(d["checked"], d["counts"], len(d["unavailable"]))


if __name__ == "__main__":
    run(Path(sys.argv[1]))
