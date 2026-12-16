"""Staged, propensity-logged counterfactual collection on training decks."""

import argparse
from collections import Counter
from concurrent.futures import ProcessPoolExecutor, as_completed
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import time

import numpy as np
import torch
import jepa_acquisition as acquisition

from jepa_card_player import CardPlayer, model_path
from jepa_deltas import jobs
from jepa_features import digest
from jepa_impact import Impact, features, public
from jepa_worlds import manifest

MODE = "active-policy-full125"
STAGES = ((0, 48), (1, 14), (3, 8), (152, 5))


def probabilities(weights, count):
    """Inclusion probabilities with a fixed sample count and certainty units."""
    w = np.asarray(weights, dtype=float)
    if w.ndim != 1 or not np.isfinite(w).all() or (w <= 0).any() or count < 1:
        raise ValueError("invalid proposal weights")
    if count >= len(w):
        return np.ones(len(w))
    p = np.zeros_like(w)
    free = np.ones(len(w), dtype=bool)
    remaining = count
    while free.any():
        q = remaining * w[free] / w[free].sum()
        p[free] = np.minimum(1, q)
        if q.max() <= 1:
            break
        free = p < 1
        remaining = count - int((~free).sum())
    return p


def mixture(weights, losers, winner_known=True):
    """Allocate mass by the complete offline teacher result, never in play."""
    w = np.asarray(weights, dtype=float)
    losing = np.asarray(losers, dtype=bool)
    if (
        w.shape != losing.shape
        or not len(w)
        or not np.isfinite(w).all()
        or (w <= 0).any()
    ):
        raise ValueError("unsupported candidate pool")
    result = np.full(len(w), 0.20 / len(w))
    for share, mask in ((0.60, losing), (0.20, ~losing)):
        group = w * mask if winner_known and mask.any() else w
        result += share * group / group.sum()
    return result


def select(rng, p):
    # Random-order systematic PPS. Each unit has marginal probability p[i].
    order = rng.permutation(len(p))
    cum = np.cumsum(p[order])
    n = round(cum[-1])
    if (p <= 0).any() or (p > 1).any() or abs(cum[-1] - n) > 1e-7:
        raise ValueError("bad sample probabilities")
    picks = order[np.searchsorted(cum, rng.random() + np.arange(n), side="right")]
    if len(set(picks)) != n:
        raise ValueError("duplicate proposals")
    return picks.tolist()


def block(stream):
    n = struct.unpack("<I", stream.read(4))[0]
    if n > 128 * 1024 * 1024:
        raise ValueError("invalid binary record")
    data = stream.read(n)
    if len(data) != n:
        raise ValueError("short training block")
    return data


def frame(stream):
    header = json.loads(block(stream))
    return header["data"], [block(stream) for _ in range(header["count"])]


class Native:
    def __init__(self, actor, job):
        self.proc = subprocess.Popen(
            [
                actor,
                MODE,
                "train.json",
                *map(str, job["pair"]),
                "v115.json",
                "names.json",
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
        )
        self.started = False

    def send(self, obj):
        self.proc.stdin.write(json.dumps(obj).encode() + b"\n")
        self.proc.stdin.flush()

    def start(self, seed):
        self.send(seed)
        header, blobs = frame(self.proc.stdout)
        self.started = "winner" in header["end"]
        if header["seed"] != seed:
            raise ValueError("wrong teacher game")
        return header, blobs

    def query(self, depth, ids):
        self.send([depth, ids])
        records, blobs = frame(self.proc.stdout)
        if [r[0] for r in records] != ids:
            raise ValueError("unmatched branches")
        return [(k, v, blobs[v["x"]] if "x" in v else None) for k, v in records]

    def close(self):
        if self.started:
            self.send([0, []])
        self.proc.stdin.close()
        self.proc.stdout.close()
        if self.proc.wait():
            raise ValueError("native collector failed")


def candidates(g, blobs):
    rows = {}
    seen = set()
    for row in g["roots"]:
        raw = blobs[row["x"]]
        for idx, other, b, a in row["options"]:
            # Menu and observation are necessary. Repeated priority passes
            # at a different observed position remain eligible.
            key = raw, row["actor"], row["base"], other
            if key in seen:
                continue
            seen.add(key)
            if idx in rows:
                raise ValueError("duplicate branch")
            rows[idx] = dict(row=row, other=other, actions=(b, a))
    return rows


def choose_stage(s, rng, rows, ids, winner, stage, count, uniform):
    if uniform:
        mass = np.ones(len(ids))
    else:
        score = [rows[i].get("priority", 1.0) for i in ids]
        losing = [rows[i]["row"]["actor"] != winner for i in ids]
        mass = mixture(score, losing, winner is not None)
    p = probabilities(mass, count)
    chosen = [ids[j] for j in select(rng, p)]
    s.append(dict(depth=stage, ids=ids, p=p.tolist(), picked=chosen))
    for j, idx in enumerate(ids):
        if idx in chosen:
            rows[idx]["prob"] = float(p[j]) * rows[idx].get("prob", 1.0)
    return chosen


def consequence(native, depth, rows, selected, boundaries, blobs, winner):
    pending = []
    for i, state, raw in native.query(depth, selected):
        trial = rows[i]
        if raw is None:
            if state.get("error") in (
                "different active root",
                "training menu did not replay",
                "no live continuation",
            ):
                raise ValueError(state["error"])
            if ("error" in state) == ("winner" in state):
                raise ValueError("bad finish")
            trial["end"] = state
            trial["at"] = depth
            continue
        seat = trial["row"]["actor"]
        before = boundaries.get((state["turn"], seat))
        same = before is not None and blobs[before] == raw
        slot = len(blobs)
        blobs.append(raw)
        trial.setdefault("views", []).append(
            dict(depth=depth, turn=state["turn"], x=slot, reference=before, same=same)
        )
        # Keep a nonzero exploration probability even for identical views.
        trial["priority"] = trial.get("proposal", trial["impact"][-1]) * (
            0.035 if same else 1.0
        )
        pending.append(i)
    return pending


def collect_game(native, seed, net, impact, uniform, *, loser=False):
    if loser and (uniform or net is not None or impact is not None):
        raise ValueError("loser control cannot use learned scores")
    g, blobs = native.start(seed)
    if "winner" not in g["end"]:
        return dict(seed=seed, end=g["end"], pair=g["pair"]), []
    winner = g["end"]["winner"]
    rows = candidates(g, blobs)
    # Store only retained roots and the paired future boundaries.
    refs = {(turn, s): idx for turn, pair in g["turns"] for s, idx in enumerate(pair)}
    rng = np.random.default_rng([seed, 3801, 2 if loser else int(uniform)])
    stages = []
    ids = list(rows)
    modern = not loser and impact.families is not None
    policy = acquisition.BUDGET if modern else STAGES
    if not uniform and modern:
        acquisition.shortlist(rows, impact.families)
    for depth, count in [(152, 5)] if uniform or loser else policy:
        if not ids:
            break
        chosen = choose_stage(stages, rng, rows, ids, winner, depth, count, uniform)
        if loser:
            stages[-1]["actors"] = [rows[i]["row"]["actor"] for i in ids]
        if depth == 0:
            items = [
                public(
                    rows[i]["row"],
                    rows[i]["other"],
                    rows[i]["actions"],
                    raw=blobs[rows[i]["row"]["x"]],
                )
                for i in chosen
            ]
            x = features(net, items)
            for i, p in zip(chosen, impact.predict(x), strict=True):
                rows[i].update(impact=p.tolist(), priority=float(p[-1]))
                if impact.families:
                    score = acquisition.priority(rows[i], impact.families, winner)
                    rows[i].update(proposal=score, priority=score)
            ids = chosen
        else:
            ids = consequence(native, depth, rows, chosen, refs, blobs, winner)
            if not uniform and modern and ids:
                acquisition.rescore(net, rows, ids, blobs, winner)
    kept = []
    payload = []
    mapping = {}

    def retain(k):
        if k is None:
            return None
        if k not in mapping:
            mapping[k] = len(payload)
            payload.append(blobs[k])
        return mapping[k]

    for idx, r in rows.items():
        if "views" not in r and "end" not in r:
            continue
        row = r["row"]
        seat = row["actor"]
        r["row"] = {k: v for k, v in row.items() if k != "options"}
        r["row"]["x"] = retain(row["x"])
        r["id"] = idx
        r["teacher"] = [retain(refs.get((row["turn"] + h, seat))) for h in (1, 3)]
        for view in r.get("views", []):
            for k in ("x", "reference"):
                view[k] = retain(view[k])
        kept.append(r)
    # The reference digest covers every decision and boundary in both arms.
    ref = hashlib.sha256(json.dumps(g, sort_keys=True).encode())
    for raw in blobs[: len(refs) + len(g["roots"])]:
        ref.update(raw)
    return (
        dict(
            seed=seed,
            pair=g["pair"],
            end=g["end"],
            teacher=ref.hexdigest(),
            generation=2 if modern else 1,
            loser=loser,
            candidates=len(rows),
            stages=stages,
            trials=kept,
        ),
        payload,
    )


def save(path, record, raw):
    temp = path.with_suffix(".tmp.npz")
    np.savez_compressed(
        temp,
        meta=json.dumps(record, separators=(",", ":")),
        offsets=np.cumsum([0] + list(map(len, raw))),
        blob=np.frombuffer(b"".join(raw), np.uint8),
    )
    temp.replace(path)


def read(path):
    with np.load(path, allow_pickle=False) as f:
        record = json.loads(str(f["meta"]))
        blob = f["blob"]
        off = f["offsets"]
    return record, [blob[a:b].tobytes() for a, b in zip(off[:-1], off[1:])]


def validate(record):
    if "error" in record["end"]:
        if record.get("stages") or record.get("trials") or "winner" in record["end"]:
            raise ValueError("invalid failed teacher record")
        return
    if record["end"]["winner"] not in (0, 1, None):
        raise ValueError("invalid winner")
    if not record["stages"]:
        if record["candidates"] or record["trials"]:
            raise ValueError("missing stages")
        return
    trials = {r["id"]: r for r in record["trials"]}
    uniform = record["uniform"]
    policy = acquisition.BUDGET if record.get("generation", 1) == 2 else STAGES
    loser = record.get("loser", False)
    if loser and uniform:
        raise ValueError("ambiguous sampler")
    plan = [(152, 5)] if uniform or loser else policy
    rng = np.random.default_rng([record["seed"], 3801, 2 if loser else int(uniform)])
    expected = record["stages"][0]["ids"]
    if (
        len(expected) != record["candidates"]
        or not expected
        or len(record["stages"]) > len(plan)
    ):
        raise ValueError("bad initial candidate pool")
    paths = Counter()
    boundaries = Counter()
    finishes = set()
    for j, stage in enumerate(record["stages"]):
        depth, budget = plan[j]
        p = dict(zip(stage["ids"], stage["p"], strict=True))
        if (
            stage["depth"] != depth
            or stage["ids"] != expected
            or len(stage["picked"]) != min(budget, len(p))
            or not set(stage["picked"]) <= p.keys()
            or len(p) != len(stage["ids"])
            or len(set(stage["picked"])) != len(stage["picked"])
            or abs(sum(p.values()) - len(stage["picked"])) > 1e-7
            or any(not 0 < v <= 1 for v in p.values())
        ):
            raise ValueError("invalid sampling log")
        if uniform and not np.allclose(stage["p"], len(stage["picked"]) / len(p)):
            raise ValueError("nonuniform control")
        if loser:
            seats = stage["actors"]
            winner = record["end"]["winner"]
            if len(seats) != len(p) or not set(seats) <= {0, 1}:
                raise ValueError("invalid sampling seats")
            mass = mixture(
                np.ones(len(p)), [s != winner for s in seats], winner is not None
            )
            if not np.allclose(
                stage["p"], probabilities(mass, budget), rtol=1e-12, atol=0
            ):
                raise ValueError("invalid loser mixture")
            for idx, seat in zip(stage["ids"], seats, strict=True):
                if idx in trials and trials[idx]["row"]["actor"] != seat:
                    raise ValueError("changed seat")
        if stage["picked"] != [expected[i] for i in select(rng, np.array(stage["p"]))]:
            raise ValueError("sampling replay mismatch")
        expected = []
        for i in stage["picked"]:
            paths[i] = paths.get(i, 1.0) * p[i]
            if not depth:
                expected.append(i)
                continue
            if i not in trials:
                raise ValueError("unlogged simulation")
            r = trials[i]
            if r.get("at") == depth:
                end = r["end"]
                if ("winner" in end) == ("error" in end) or end.get("winner") not in (
                    0,
                    1,
                    None,
                ):
                    raise ValueError("invalid terminal")
                finishes.add(i)
            else:
                if depth == 152 or len(r.get("views", [])) <= boundaries[i]:
                    raise ValueError("missing branch result")
                v = r["views"][boundaries[i]]
                if v["depth"] != depth or v["turn"] != r["row"]["turn"] + depth:
                    raise ValueError("misaligned boundary")
                boundaries[i] += 1
                expected.append(i)
    if expected:
        raise ValueError("truncated sampling stages")
    for r in record["trials"]:
        if (
            len(r.get("views", [])) != boundaries[r["id"]]
            or ("end" in r) != (r["id"] in finishes)
            or not 0 < r["prob"] <= 1
            or not np.isclose(paths[r["id"]], r["prob"], rtol=1e-11, atol=0)
        ):
            raise ValueError("invalid decision propensity")
    expected = set()
    if record["stages"]:
        first_simulation = 0 if uniform or loser else 1
        expected = set(record["stages"][first_simulation]["picked"])
    if len(expected) != len(record["trials"]) or expected != {
        r["id"] for r in record["trials"]
    }:
        raise ValueError("missing decisions")


def deal_weights(groups):
    """Target equal deal mass, as in the uniform control. Limit the
    contribution to the size of an equally informative uniform sample.
    This ratio estimate trades finite-sample bias for stability.
    """
    if not groups:
        raise ValueError("no active completions")
    pieces = []
    for group in groups:
        p = np.asarray(group, dtype=float)
        if not len(p) or not np.isfinite(p).all() or (p <= 0).any() or (p > 1).any():
            raise ValueError("invalid active propensity")
        inv = 1 / p
        pieces.append(inv / inv.sum())
    w = np.concatenate(pieces)
    return w * (w.sum() / np.square(w).sum())


def training_rows(root, folder, checkpoint):
    """Refresh the proposal model using inverse conditional selection weights.
    Only fully observed terminal branches supply labels. Keep the separate
    uniform control for measuring the proposal rather than tuning it.
    """
    cfg = json.loads((folder / "settings.json").read_text())
    data = json.loads((folder / "result.json").read_text())
    path = root / cfg["selector"] / "impact.pt"
    if digest(path) != cfg["impact"] or data["settings"] != digest(
        folder / "settings.json"
    ):
        raise ValueError("invalid active-learning data")
    meta = torch.load(path, weights_only=True, map_location="cpu")["meta"]
    if meta["checkpoint"] != checkpoint or cfg["plan"] != schedule(
        (cfg["plan"][0]["seed"] - 240000000) // 101, len(cfg["plan"])
    ):
        raise ValueError("wrong active learning split")
    net = CardPlayer(None, model_path(root, meta["model"])).net
    items = []
    labels = []
    costs = []
    weights = []
    for i, job in enumerate(cfg["plan"]):
        dest = folder / f"{i:05}-0.npz"
        if digest(dest) != data["files"][dest.name]:
            raise ValueError("changed active trajectory")
        g, blobs = read(dest)
        validate(g)
        if (
            g["seed"] != job["seed"]
            or g["pair"] != job["pair"]
            or g["uniform"]
            or g.get("loser")
        ):
            raise ValueError("wrong training game")
        probabilities = []
        for r in g.get("trials", []):
            if "winner" not in r.get("end", {}):
                continue
            row = r["row"]
            items.append(public(row, r["other"], r["actions"], blobs[row["x"]]))
            before = g["end"]["winner"] == row["actor"]
            after = r["end"]["winner"] == row["actor"]
            labels.append(
                0 if after and not before else 1 if before and not after else 2
            )
            costs.append(1 + r["end"]["turn"] - row["turn"])
            probabilities.append(r["prob"])
        if probabilities:
            weights.append(probabilities)
    x = np.concatenate(
        [features(net, items[i : i + 64]) for i in range(0, len(items), 64)]
    )
    return x, np.array(labels), np.array(costs), deal_weights(weights)


def cpu():
    t = os.times()
    return t.user + t.system + t.children_user + t.children_system


def init(root, selector):
    global ACTOR, NET, HEAD
    torch.set_num_threads(1)
    state = torch.load(
        root / selector / "impact.pt", map_location="cpu", weights_only=True
    )
    path = model_path(root, state["meta"]["model"])
    if digest(path) != state["meta"]["checkpoint"]:
        raise ValueError("wrong proposal transformer")
    NET = CardPlayer(None, path).net
    HEAD = Impact(state)
    ACTOR = root / ("actor-bulk" if HEAD.families else "actor-stages")


def play(args):
    path, job, seed, uniform = args
    if not path.exists():
        before, c = time.monotonic(), cpu()
        native = Native(ACTOR, job)
        try:
            g, raw = collect_game(native, seed, NET, HEAD, uniform)
        finally:
            native.close()
        g.update(seconds=time.monotonic() - before, cpu=cpu() - c, uniform=uniform)
        validate(g)
        save(path, g, raw)
    g, _ = read(path)
    validate(g)
    if g["seed"] != seed or g["pair"] != job["pair"] or g["uniform"] != uniform:
        raise ValueError("different active trial")
    return g


def schedule(start, count):
    # Independent seeds and strictly training-only decks, excluding validation
    # within the training corpus as well as the entire campaign evaluation.
    plan = [job for job in jobs(0) if job["fold"] == 0]
    if not 0 <= start < 100000 or not 1 <= count <= 100000 - start:
        raise ValueError("invalid schedule")
    return [
        dict(
            pair=plan[i % len(plan)]["pair"],
            format=plan[i % len(plan)]["format"],
            seed=240000000 + 101 * i,
        )
        for i in range(start, start + count)
    ]


def collect(root, out, selector, start, count, workers):
    from jepa_active_report import summarize

    plan = schedule(start, count)
    state = torch.load(
        root / selector / "impact.pt", map_location="cpu", weights_only=True
    )
    modern = "families" in state
    actor = "actor-bulk" if modern else "actor-stages"
    cfg = dict(
        plan=plan,
        selector=selector,
        impact=digest(root / selector / "impact.pt"),
        actor_name=actor,
        actor=digest(root / actor),
        source={
            n: digest(Path(__file__).with_name(n))
            for n in (
                "jepa_active.py",
                "jepa_acquisition.py",
                "jepa_active_report.py",
                "view.rs",
                "jepa_impact.py",
                "jepa_transformer.py",
                "jepa_card_player.py",
                "deltas.rs",
                "cantrip_lab.rs",
            )
            if Path(__file__).with_name(n).exists()
        },
        files={n: digest(n) for n in ("v115.json", "train.json", "names.json")},
        stages=[list(v) for v in (acquisition.BUDGET if modern else STAGES)],
    )
    manifest(out, cfg)
    tasks = [
        (out / f"{i:05}-{int(u)}.npz", job, job["seed"], u)
        for i, job in enumerate(plan)
        for u in (False, True)
    ]
    with ProcessPoolExecutor(
        workers, initializer=init, initargs=(root, selector)
    ) as pool:
        futures = [pool.submit(play, t) for t in tasks]
        try:
            for i, future in enumerate(as_completed(futures), 1):
                future.result()
                if i <= 2 or i % 8 == 0:
                    print(i, len(tasks), flush=True)
        finally:
            for f in futures:
                f.cancel()
    summarize(root, out)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--selector", default="impact-1")
    p.add_argument("--start", type=int, default=0)
    p.add_argument("--count", type=int, default=48)
    p.add_argument("--workers", type=int, default=3)
    collect(**vars(p.parse_args()))
