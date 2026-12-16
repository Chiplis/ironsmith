"""Frozen v125-64 features for next-choice and turn-boundary JEPA experiments."""

import gzip
import hashlib
import json
import sys
from pathlib import Path

import numpy as np
import torch
from network import dataset, restore, model, vocabulary_hash
from volume import draws
from rollouts import pairs

BASE = "v125-64.pt"
PASS = model.LAYOUT["toks"].index("Pass") + 1
CAST = model.LAYOUT["actions"].index("CastSpell") + 1
BATTLE = model.LAYOUT["zones"].index("battlefield") + 1
STACK = model.LAYOUT["zones"].index("stack") + 1


def digest(f):
    return hashlib.sha256(Path(f).read_bytes()).hexdigest()


def unpack(raw):
    # Only x, never the collector's teacher index, hand labels, or game result.
    return dataset.decode(
        np.frombuffer(b"".join(raw), np.uint8),
        np.cumsum([0] + list(map(len, raw))),
        np.arange(len(raw)),
    )


def board(d):
    k, c, n = d["kind"], d["cats"], d["nums"]
    p = n[:, 1:3]
    seat = p[:, :, 18].argmax(1)
    me, them = (p[np.arange(len(k)), i] for i in (seat, 1 - seat))
    zones, ctrl = c[:, :, 0], c[:, :, 2]
    card = k == 3
    stack = card & (zones == STACK)

    def totals(who):
        field = card & (zones == BATTLE) & (ctrl == who)
        creature = field & (n[:, :, 5] > 0)
        land = field & (n[:, :, 8] > 0)
        untapped = n[:, :, 76] == 0
        return np.stack(
            [
                field.sum(1) / 8,
                land.sum(1) / 6,
                (land & untapped).sum(1) / 6,
                creature.sum(1) / 4,
                (creature & untapped).sum(1) / 4,
                (creature * n[:, :, 0]).sum(1) / 2,
                (creature * n[:, :, 1]).sum(1) / 2,
                (creature * n[:, :, 80]).sum(1) / 4,
                ((ctrl == who) & stack).sum(1) / 2,
            ],
            1,
        )

    player = [0, 1, 4, 6, 7, 8, 9, 10, 11, 12, 13, 19, 20]
    return np.concatenate(
        [
            me[:, player],
            them[:, player],
            totals(1),
            totals(2),
            n[:, 0, [0, 6, 7, 8, 28, 30]],
            np.eye(13)[c[:, 0, 3]],
            np.eye(28)[c[:, 0, 4]],
        ],
        1,
    ).astype("f")


@torch.no_grad()
def encode(net, d, *, serving=False):
    i, t = np.nonzero(d["legal"])
    c, p, n = d["cats"], d["ptrs"], d["nums"]
    ref = p[i, t, 0]
    r = np.where(ref == 255, 0, ref)
    token = c[i, t, 7]
    action = c[i, t, 8]
    nums = n[i, r]
    obj = np.concatenate([nums[:, :22], nums[:, 69:89], c[i, r, 1:3]], 1)
    obj[ref == 255] = 0
    side = np.concatenate(
        [np.eye(30)[token], np.eye(13)[action], n[i, t, :14], obj], 1
    ).astype("f")
    if net is None:
        return dict(
            state=board(d), option=side, card=d["card"][i, r], count=d["legal"].sum(1)
        )
    device = net.table.device
    ins = tuple(torch.from_numpy(d[k]).to(device) for k in model.INPUTS[:-1])
    h, z = net.body(*ins)
    logits = net.policy(h).squeeze(-1)
    ids, sel = (torch.as_tensor(v, device=device) for v in (i, t))
    a = h[ids, sel].cpu().numpy()
    scores = logits[ids, sel].cpu().numpy()
    # Same representation and pointer features are computed at deployment.
    features = dict(
        state=np.concatenate([z.cpu().numpy(), board(d)], 1),
        option=np.concatenate([a, side], 1),
        card=d["card"][i, r],
        prior=scores,
        count=d["legal"].sum(1),
    )
    if serving:
        features["value"] = net.value_parts(z)[0].cpu().numpy()
        features["belief"] = net.belief(h).squeeze(-1).cpu().numpy()
    return features


def make_shard(net, games):
    rows = []
    meta = []
    for g, valid in games:
        if g["error"]:
            continue
        if "seat" in g:
            raise ValueError("expected teacher game")
        next_seat = {}
        # Forward order for minibatches. Each link stays inside one seat and game.
        start = len(rows)
        end = start + len(g["rows"])
        labels = []
        for j, r in reversed(list(enumerate(g["rows"]))):
            s = r["actor"]
            if s not in (0, 1) or "visits" in r:
                raise ValueError("invalid teacher")
            after = next_seat.get(s)
            future = after[0] if after else -1
            boundary = (
                future if after and after[1] != r["turn"] else after[2] if after else -1
            )
            next_seat[s] = (start + j, r["turn"], boundary)
            labels.append(
                (r["base"], future, boundary, g["seed"], s, int(valid), r["turn"])
            )
        meta.extend(labels[::-1])
        rows.extend(bytes.fromhex(r["x"]) for r in g["rows"])
        assert len(rows) == end
    parts = []
    for i in range(0, len(rows), 192):
        raw = rows[i : i + 192]
        d = unpack(raw)
        if any(
            x[0] != 4
            or x[5]
            or x[3] + x[4] != x[2]
            or x[4] < 2
            or not d["legal"][j, x[3] : x[2]].all()
            or not (0 <= meta[i + j][0] < x[4])
            for j, x in enumerate(raw)
        ):
            raise ValueError("illegal option")
        parts.append(encode(net, d))
    result = {
        k: np.concatenate([v[k] for v in parts]).astype(
            "i4" if k in ("count", "card") else "f2"
        )
        for k in parts[0]
    }
    result["meta"] = np.asarray(meta, "i4")
    if not all(np.isfinite(v).all() for v in result.values()):
        raise ValueError("bad features")
    return result


def build(out, shards=192):
    out.mkdir(parents=True, exist_ok=True)
    panel = draws()
    net = restore(BASE).to("mps" if torch.backends.mps.is_available() else "cpu")
    stamp = dict(net=digest(BASE), vocab=vocabulary_hash(), source=digest(__file__))
    manifest = out / "source.json"
    if manifest.exists() and json.loads(manifest.read_text()) != stamp:
        raise ValueError("changed cache source")
    manifest.write_text(json.dumps(stamp))
    for i in range(shards + 24):
        bridge = i >= shards
        j = i - shards if bridge else i
        name = "bridge" if bridge else "teacher"
        path = Path(name) / f"{j:04}.json.gz"
        dest = out / f"{name}-{j:04}.npz"
        if dest.exists():
            with np.load(dest) as data:
                if data["digest"].item() != digest(path):
                    raise ValueError("changed data")
            continue
        games = json.loads(gzip.decompress(path.read_bytes()))
        if len(games) != (2 if bridge else 6):
            raise ValueError("missing games")
        pair = pairs[j] if bridge else panel[j % len(panel)]
        for n, g in enumerate(games):
            if g["seed"] != (125400000 if bridge else 125000000) + j * 100 + n or tuple(
                g["pair"]
            ) != tuple(pair):
                raise ValueError("deal mismatch")
        data = make_shard(
            net, [(g, not bridge and j < 48 and n == 5) for n, g in enumerate(games)]
        )
        tmp = dest.with_suffix(".tmp.npz")
        np.savez_compressed(tmp, digest=digest(path), **data)
        tmp.replace(dest)
        print(name, j, len(data["state"]), flush=True)


if __name__ == "__main__":
    build(Path(sys.argv[1]))
