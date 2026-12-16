"""Compare JEPA-predicted and simulated changes before allocating deep search."""

from pathlib import Path
import sys, json
import numpy as np
import torch
from torch.nn import functional as F
from jepa_card_player import CardPlayer
from jepa_card_train import inputs
from jepa_contrast import groups
from jepa_features import digest
from jepa_frontier import check, load
from jepa_worlds import manifest
from jepa_long_paths import SPLIT, LIMIT

MODEL = "cards-medium-8"
START = 8


def checkpoint(a):
    home = a / MODEL
    spec = load(home / "settings.json")
    result = load(home / "result.json")
    check(
        spec["weight"] == 1
        and spec["epochs"] == 1
        and spec["parameters"] == 5259604
        and len(spec["shards"]) == spec["limit"] == START
        and spec["shards"] == load(a / "paths-38/settings.json")["shards"][:START],
        "wrong card model",
    )
    check(result["sha256"] == digest(home / "model.pt"), "wrong parameters")
    net = CardPlayer(None, home / "model.pt").net
    resume = torch.load(home / "resume.pt", map_location="cpu", weights_only=True)
    check(
        resume["config"] == spec
        and resume["step"] == result["history"][-1]["step"]
        and resume["seen"] == result["history"][-1]["seen"]
        and all(torch.equal(v, resume["net"][k]) for k, v in net.state_dict().items()),
        "unmatched moving average",
    )
    ema = net.target()
    ema.load_state_dict(resume["target"])
    return net, ema.eval()


def cos(a, b):
    return F.cosine_similarity(a, b, dim=-1).clamp(-1.0, 1.0)


def difference(x):
    return x[:, 1] - x[:, 0]


@torch.inference_mode()
def features(net, ema, root, moves, observations):
    """Inputs are the visible root and two first-boundary observations from the same seat."""
    legal = root[-1]
    check(
        moves.ndim == 2
        and moves.shape == (len(legal), 2)
        and (moves[:, 0] != moves[:, 1]).all()
        and (moves >= 0).all()
        and (moves < legal.shape[1]).all()
        and legal.gather(1, moves).all(),
        "invalid move",
    )
    who = root[-2][:, 1:3, 18].argmax(1)
    check(
        torch.equal(observations[-2][:, 1:3, 18].argmax(1), who.repeat_interleave(2)),
        "opponent boundary",
    )
    tokens, z = net.encoder(root)
    act = net.select(tokens, moves)
    target = ema(observations)[1].reshape(len(z), 2, -1)
    observed = difference(target)

    def distance(x):
        return (1 - cos(x[:, 0], x[:, 1])).clamp(0, 2)

    def rms(x):
        return x.square().mean(1).sqrt()

    descriptor = [
        net.value(z).flatten().sigmoid(),
        distance(act),
        rms(difference(act)),
        legal.sum(1).float() / 8,
    ]
    logits = net.policy(act).squeeze(2)
    descriptor.extend([logits[:, 0], logits[:, 1], difference(logits)])
    nuisance = [distance(target), rms(observed)]
    history = []
    for i in (0, 1):
        v, q = net.forecast(
            z[:, None].expand_as(act), act, torch.full((len(z), 1), i, dtype=torch.long)
        )
        delta = difference(v)
        history.append(delta)
        # Q and termination predictions are nuisance controls. They too use the
        # dynamics network. Only explicit representation agreement is ablated.
        for s in (q.sigmoid(), net.finish(v).squeeze(2).sigmoid()):
            descriptor.extend([s[:, 0], s[:, 1], difference(s), abs(difference(s))])
        nuisance.extend([distance(v), rms(delta)])
    nuisance.append(cos(*history))
    out = dict(
        control=torch.stack(descriptor, 1),
        magnitude=torch.stack(nuisance, 1),
        deltas=torch.stack([observed, *history], 1),
    )
    check(
        all(torch.isfinite(r).all() for r in out.values()), "nonfinite card predictions"
    )
    return {k: t.numpy() for k, t in out.items()}


def pack(a, j, net, ema, sha, h):
    root = a / "card-data-0" / f"{j:03}.npz"
    ref = a / "long-paths" / root.name
    check(
        START <= j < LIMIT and digest(root) == sha and digest(ref) == h,
        "changed inputs",
    )
    with np.load(root, allow_pickle=False) as s:
        e = s["examples"]
        rows = e[e["base"] != e["action"]]
        shard = dict(blob=s["blob"], offsets=s["offsets"])
    # Selection and alignment are outside the model. Neither outcomes nor
    # later state identifiers enter the encoder or the feature calculations.
    ids = np.column_stack([rows["reference"][:, 0], rows["future"][:, 0]])
    with np.load(ref, allow_pickle=False) as d:
        for k in ("deal", "seat", "turn"):
            check(np.array_equal(d[k], rows[k]), "wrong pair order " + k)
        check(np.array_equal(d["end"][:, :, 0], ids < 0), "wrong first observation")
    ok = (ids >= 0).all(1)
    pos = np.flatnonzero(ok)
    data = []
    for start in range(0, len(pos), 32):
        ix = pos[start : start + 32]
        seat = rows["seat"][ix]
        x = inputs(shard, rows["state"][ix], seat)
        step = inputs(shard, ids[ix].reshape(-1), np.repeat(seat, 2))
        moves = torch.from_numpy(
            np.column_stack([rows["base"][ix], rows["action"][ix]]).astype(np.int64)
        )
        data.append(features(net, ema, x, moves, step))
    arrays = {k: rows[k] for k in ("deal", "seat", "turn")}
    arrays["live"] = ok
    for k in data[0]:
        observed = np.concatenate([z[k] for z in data])
        all_rows = np.zeros((len(rows), *observed.shape[1:]), dtype=np.float32)
        all_rows[ok] = observed
        arrays[k] = all_rows
    return arrays


def run(a):
    torch.set_num_threads(1)
    src = a / "long-paths"
    out = a / "alignment"
    summary = load(src / "result.json")
    shards = load(a / "paths-38/settings.json")["shards"]
    check(
        len(shards) == LIMIT == 38
        and SPLIT == 24
        and load(src / "settings.json")["paths"] == digest(a / "paths-38/result.json"),
        "wrong corpus",
    )
    groups(shards, START)
    groups(shards, SPLIT)
    net, ema = checkpoint(a)
    manifest(
        out,
        dict(
            model=MODEL,
            source=digest(src / "result.json"),
            shards=shards,
            weights={
                k: digest(a / MODEL / k)
                for k in ("model.pt", "resume.pt", "settings.json")
            },
            code={
                k: digest(Path(__file__).with_name(k))
                for k in (
                    "jepa_alignment.py",
                    "jepa_card_player.py",
                    "jepa_transformer.py",
                    "jepa_card_train.py",
                    "network.py",
                )
            },
            start=START,
            split=SPLIT,
            limit=LIMIT,
            rule="Freeze 8-shard JEPA. Use only the turn-one observation for each line, acting perspective. Skip terminal pairs. Compare observed EMA differences to predicted one- and three-turn latent differences.",
        ),
    )
    parts = []
    for j in range(START, LIMIT):
        dest = out / f"{j:03}.npz"
        if not dest.exists():
            data = pack(a, j, net, ema, shards[j], summary["parts"][j]["sha"])
            tmp = dest.with_suffix(".tmp.npz")
            np.savez_compressed(tmp, **data)
            tmp.replace(dest)
        with np.load(dest, allow_pickle=False) as d:
            entry = dict(
                shard=j,
                sha=digest(dest),
                count=len(d["deal"]),
                live=int(d["live"].sum()),
            )
        parts.append(entry)
        print(j, entry["count"], entry["live"], flush=True)
    result = dict(
        plan=digest(out / "settings.json"),
        parts=parts,
        count=sum(p["count"] for p in parts),
        live=sum(p["live"] for p in parts),
    )
    (out / "result.tmp").write_text(json.dumps(result, indent=2) + "\n")
    (out / "result.tmp").replace(out / "result.json")


if __name__ == "__main__":
    run(Path(sys.argv[1]))
