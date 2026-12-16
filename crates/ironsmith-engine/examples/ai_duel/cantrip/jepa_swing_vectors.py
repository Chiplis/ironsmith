"""Frozen card-transformer contrasts for legal alternatives on disjoint training matchups."""

from pathlib import Path
import json, sys, time, hashlib
import torch
import numpy as np
from jepa_card_player import CardPlayer, visible
from jepa_features import digest
from jepa_frontier import check, load
from jepa_worlds import manifest
from jepa_boundaries import schedule

HERE = Path(__file__).resolve().parent
MODELS = {
    "control": "cards-control-8",
    "jepa": "cards-small-8",
    "medium": "cards-medium-8",
}
FIRST = 8
SPLIT = 24
LIMIT = 38


def parts(jobs):
    groups = []
    for start, end in [(0, FIRST), (FIRST, SPLIT), (SPLIT, LIMIT)]:
        seg = jobs[8 * start : 8 * end]
        g = {tuple(sorted(j["pair"])) for j in seg}
        check(
            len(g) == 8 * (end - start) and all(g.isdisjoint(done) for done in groups),
            "overlapping matchups",
        )
        groups.append(g)
    return list(map(len, groups))


def setup(a):
    out = a / "swing-vectors"
    cfg = load(a / "paths-38/settings.json")
    check(
        cfg["split"] == SPLIT and len(cfg["shards"]) == LIMIT, "training panels changed"
    )
    hashes = {}
    configs = []
    for key, name in MODELS.items():
        c = load(a / name / "settings.json")
        r = load(a / name / "result.json")
        sha = digest(a / name / "model.pt")
        check(
            c["limit"] == FIRST
            and c["shards"] == cfg["shards"][:FIRST]
            and sha == r["sha256"]
            and c["size"] == ("medium" if key == "medium" else "small")
            and c["weight"] == int(key != "control"),
            "wrong checkpoint",
        )
        configs.append(c)
        hashes[key] = dict(
            name=name,
            checkpoint=sha,
            settings=digest(a / name / "settings.json"),
            report=digest(a / name / "result.json"),
        )
    check(dict(configs[0], weight=1.0) == configs[1], "unmatched experiment")
    groups = parts(schedule(4))
    earlier = load(a / "long-paths/result.json")
    check(
        earlier["settings"] == digest(a / "long-paths/settings.json"), "wrong decisions"
    )
    manifest(
        out,
        dict(
            models=hashes,
            groups=groups,
            inputs=cfg["shards"],
            long_paths=digest(a / "long-paths/result.json"),
            sources={
                name: digest(HERE / name)
                for name in (
                    "jepa_swing_vectors.py",
                    "test_jepa_swing_vectors.py",
                    "jepa_card_player.py",
                    "jepa_transformer.py",
                    "jepa_features.py",
                    "jepa_boundaries.py",
                    "jepa_race.py",
                    "network.py",
                    "build.py",
                )
            },
            first=FIRST,
            split=SPLIT,
            limit=LIMIT,
            design="Checkpoints trained on the first eight training shards. Fit the outcome direction on shards 8 through 23. Score 24 through 37. Only currently visible menus enter the frozen networks. No future tokens or outcomes are features.",
            features="Alternative minus teacher in contextual option embeddings and predicted future embeddings at one and three turns. Also save signed win-score differences at both horizons.",
        ),
    )
    return out, cfg, earlier


def menus(a, j, plan, reference):
    p = a / f"card-data-0/{j:03}.npz"
    q = a / f"long-paths/{j:03}.npz"
    check(
        FIRST <= j < LIMIT
        and digest(p) == plan["shards"][j]
        and digest(q) == reference["parts"][j]["sha"],
        "bad training input",
    )
    with np.load(p, allow_pickle=False) as d, np.load(q, allow_pickle=False) as verify:
        e = d["examples"]
        selected = e[e["action"] != e["base"]]
        check(
            all(
                np.array_equal(selected[k], verify[k]) for k in ("turn", "seat", "deal")
            ),
            "misaligned boundary prompts",
        )
        raw = d["blob"]
        offsets = d["offsets"]
        batch = []
        for row in selected:
            i = row["state"]
            blob = raw[offsets[i] : offsets[i + 1]].tobytes()
            batch.append((blob, int(row["seat"]), int(row["base"]), int(row["action"])))
    return batch


def validate(blob, seat, base, alt):
    check(
        len(blob) >= 7 and blob[0] == 4 and seat in (0, 1) and blob[5] == 0,
        "unsupported observation",
    )
    start, count = blob[3:5]
    mask = int.from_bytes(blob[6 : 6 + (count + 7) // 8], "little")
    check(
        start + count == blob[2]
        and mask == 2**count - 1
        and start <= base < start + count
        and start <= alt < start + count
        and base != alt,
        "bad option pair",
    )


@torch.inference_mode()
def forward(net, batch):
    check(bool(batch), "empty batch")
    raw, seats, bases, alts = zip(*batch)
    check(len(set(seats)) == 1, "mixed perspectives")
    for row in batch:
        validate(*row)
    tokens, z = net.encoder(visible(list(raw), seats[0]))
    action = net.select(tokens, torch.tensor(list(zip(bases, alts))))
    diffs = [action[:, 1] - action[:, 0]]
    gaps = []
    for horizon in (0, 1):
        future, q = net.forecast(
            z[:, None].expand_as(action), action, torch.full((len(batch), 1), horizon)
        )
        diffs.append(future[:, 1] - future[:, 0])
        prob = q.sigmoid()
        gaps.append(prob[:, 1] - prob[:, 0])
    result = dict(delta=torch.stack(diffs, 1).numpy(), q=torch.stack(gaps, 1).numpy())
    check(all(np.isfinite(v).all() for v in result.values()), "invalid predictions")
    return result


def extract(model, batch):
    order = sorted(range(len(batch)), key=lambda i: batch[i][1])
    scores = []
    for s in (0, 1):
        ids = [i for i in order if batch[i][1] == s]
        for start in range(0, len(ids), 48):
            scores.append(forward(model, [batch[i] for i in ids[start : start + 48]]))
    return {
        k: np.concatenate([b[k] for b in scores])[np.argsort(order)]
        for k in ("delta", "q")
    }


def run(a, only):
    torch.set_num_threads(1)
    check(only or (a / "swing-vectors/settings.json").exists(), "register first")
    out, cfg, reference = setup(a)
    if only:
        return
    models = {
        k: CardPlayer(None, a / name / "model.pt").net for k, name in MODELS.items()
    }
    sig = digest(out / "settings.json")
    files = {}
    counts = [0, 0]
    for i in range(FIRST, LIMIT):
        p = out / f"{i:03}.npz"
        batch = menus(a, i, cfg, reference)
        ids = np.asarray([hashlib.sha256(r[0]).hexdigest() for r in batch])
        if not p.exists():
            data = dict(plan=sig, ids=ids, slots=np.array([r[1:] for r in batch]))
            for key, net in models.items():
                for name, x in extract(net, batch).items():
                    data[key + "_" + name] = x
            with p.with_suffix(".tmp").open("wb") as f:
                np.savez(f, **data)
            p.with_suffix(".tmp").replace(p)
        with np.load(p, allow_pickle=False) as d:
            check(
                str(d["plan"]) == sig
                and np.array_equal(d["ids"], ids)
                and np.array_equal(d["slots"], [r[1:] for r in batch]),
                "changed prompts",
            )
            for key in MODELS:
                check(
                    d[key + "_delta"].shape
                    == (len(batch), 3, 240 if key == "medium" else 128)
                    and d[key + "_q"].shape == (len(batch), 2),
                    "lost examples",
                )
        counts[int(i >= SPLIT)] += len(batch)
        files[p.name] = digest(p)
        print(i, counts, round(time.process_time(), 1), flush=True)
    check(counts[1] == 2388, "missing checks")
    (out / "result.tmp").write_text(
        json.dumps(
            dict(plan=sig, files=files, counts=counts, cpu=time.process_time()),
            indent=2,
        )
        + "\n"
    )
    (out / "result.tmp").replace(out / "result.json")


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
