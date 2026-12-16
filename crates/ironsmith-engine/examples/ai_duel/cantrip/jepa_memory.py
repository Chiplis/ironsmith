"""Remember the acting seat's last priority action on this turn, relative to passing."""

from pathlib import Path
import hashlib, json, sys, time
from collections import Counter
from functools import lru_cache
import torch
import numpy as np
from jepa_features import digest, unpack, CAST, PASS
from jepa_frontier import load, check
from jepa_worlds import manifest
from jepa_swing_vectors import forward, parts, FIRST, SPLIT, LIMIT, MODELS
from jepa_card_player import CardPlayer
from jepa_deltas import jobs
from network import model

HERE = Path(__file__).resolve().parent
ARMS = ("jepa", "control")
FIELDS = ("actor", "turn", "ask", "base", "x")
ACTIVATE = model.LAYOUT["actions"].index("ActivateAbility") + 1
LAND = model.LAYOUT["actions"].index("PlayLand") + 1
KINDS = {LAND: 1, CAST: 2, ACTIVATE: 3}
SOURCE = {"na": 0, "absent": 1, "visible": 2}


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def visible_row(r):
    check(
        not set(r).intersection(
            {"truth", "seed", "end", "winner", "label", "outcome", "sampled_opponent"}
        ),
        "private fields",
    )
    return {k: r[k] for k in FIELDS}


@lru_cache(maxsize=128)
def decode(raw, seat):
    check(
        len(raw) >= 8 and raw[0] == 4 and raw[5] == 0 and seat in (0, 1), "bad prompt"
    )
    d = unpack([raw])
    check(int(d["nums"][0, 1:3, 18].argmax()) == seat, "wrong perspective")
    return d["cats"][0], d["ptrs"][0], d["legal"][0]


def observation(r, seat):
    check(
        set(r) == set(FIELDS)
        and r["actor"] == seat
        and type(r["turn"]) is int
        and r["turn"] > 0,
        "need own visible menu",
    )
    raw = bytes.fromhex(r["x"])
    cats, ptr, legal = decode(raw, seat)
    z, n = raw[3:5]
    check(
        0 <= r["base"] < n
        and z + n == raw[2]
        and legal.sum() == n
        and legal[z : z + n].all(),
        "invalid base",
    )
    k = int(cats[0, 4])
    check(
        1 <= k <= len(model.LAYOUT["ask_kinds"])
        and model.LAYOUT["ask_kinds"][k - 1] == r["ask"],
        "wrong prompt kind",
    )
    return raw, cats, ptr


def action(r, seat, pick):
    raw, c, ptr = observation(r, seat)
    z, n = raw[3:5]
    check(type(pick) is int and 0 <= pick < n, "bad played action")
    if r["ask"] != "Priority":
        return None
    if c[z + pick, 7] == PASS:
        return None
    passes = np.flatnonzero(c[z : z + n, 7] == PASS)
    kind = KINDS.get(int(c[z + pick, 8]))
    if len(passes) != 1 or kind is None:
        return ()
    return raw, seat, z + int(passes[0]), z + pick, kind


class Memory:
    """Call remember after the final move, never from an unplayed proposal."""

    def __init__(self, seat):
        check(seat in (0, 1), "bad seat")
        self.seat = seat
        self.turn = 0
        self.last = None

    def remember(self, row, played):
        r = visible_row(row)
        check(r["turn"] >= self.turn, "history went backwards")
        item = action(r, self.seat, played)
        if self.turn != r["turn"]:
            self.last = None
        self.turn = r["turn"]
        if item is not None:
            self.last = item or None

    def before(self, row):
        r = visible_row(row)
        observation(r, self.seat)
        check(r["turn"] >= self.turn, "history went backwards")
        return self.last if r["turn"] == self.turn else None


def prefix(rows, root):
    """Same-seat projection. Only a strictly earlier choice can enter the state."""
    s = root["actor"]
    for idx in range(len(rows) - 1, -1, -1):
        r = rows[idx]
        if r["turn"] != root["turn"]:
            break
        if r["actor"] != s or r["ask"] != "Priority":
            continue
        move = action(visible_row(r), s, r["base"])
        if move is not None:
            return (idx, move) if move else (-1, None)
    return -1, None


def target_status(row):
    if row["ask"] != "ChooseTarget":
        return SOURCE["na"]
    _, _, ptr = observation(visible_row(row), row["actor"])
    return SOURCE["absent" if ptr[0, 3] == 255 else "visible"]


def build(a):
    v = load(a / "swing-vectors/settings.json")
    raw = load(a / "swing-vectors/result.json")
    archive = load(a / "recurrence/result.json")
    check(
        raw["plan"] == digest(a / "swing-vectors/settings.json")
        and archive["plan"] == digest(a / "recurrence/settings.json"),
        "bad prior plan",
    )
    check(
        [v["first"], v["split"], v["limit"]] == [FIRST, SPLIT, LIMIT] == [8, 24, 38]
        and v["groups"] == parts(jobs(0)) == [64, 128, 112],
        "bad split",
    )
    check(
        v["inputs"] == load(a / "recurrence/settings.json")["shards"],
        "different shards",
    )
    for k in ARMS:
        check(
            v["models"][k]["checkpoint"] == digest(a / MODELS[k] / "model.pt")
            and load(a / MODELS[k] / "settings.json")["shards"] == v["inputs"][:FIRST],
            "different pretraining",
        )
    out = a / "memory"
    manifest(
        out,
        dict(
            code={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
            teacher=digest("v115.json"),
            lists=digest("train.json"),
            schedule=digest(a / "card-games-0/settings.json"),
            vectors=digest(a / "swing-vectors/result.json"),
            roots=digest(a / "recurrence/result.json"),
            models={k: v["models"][k] for k in ARMS},
            split=[FIRST, SPLIT, LIMIT],
            scope="Disjoint unordered training matchups. Freeze two small transformers from shards 0 to 7, fit on 8 to 23, check on 24 to 37. Exclude all reserved training shards and all validation and confirmation games.",
            memory="Within this turn take the last own nonpass priority choice with a pass available. Compare that played action with passing in the earlier view. Keep its one-turn and three-turn predicted differences. Never use the current menu, an opponent observation, collector labels, or a later choice to construct that history.",
            test="Primary comparison is JEPA with history minus JEPA without history in directional log loss among all changed winners in the training check. Secondary comparisons use the matched control, action type only, and tie breaking on two resampled searches. Retain no-history rows in all arms.",
        ),
    )
    return out, v, raw, archive


def shard(a, j, v, raw, archive, plan):
    check(FIRST <= j < LIMIT, "outside training panel")
    p = a / "card-data-0" / f"{j:03}.npz"
    f = a / "recurrence" / f"{j:03}.json.gz"
    b = a / "swing-vectors" / p.name
    check(
        digest(p) == v["inputs"][j]
        and digest(f) == archive["files"][f.name]
        and digest(b) == raw["files"][p.name],
        "modified training archive",
    )
    with np.load(p, allow_pickle=False) as z:
        hashes = json.loads(str(z["meta"]))["hashes"]
    with np.load(b, allow_pickle=False) as z:
        ids, slots = z["ids"], z["slots"]
    panel = load(f)
    check(
        panel["shard"] == j
        and panel["plan"] == archive["plan"]
        and len(panel["rows"]) == len(ids),
        "wrong panel",
    )
    matched = []
    k = 0
    for job, h in zip(range(j * 8, j * 8 + 8), hashes, strict=True):
        src = a / f"card-games-0/{job:04}.json.gz"
        check(digest(src) == h, "changed trajectory")
        for g, seed in zip(load(src), plan[job]["seeds"], strict=True):
            check(
                g["seed"] == seed and list(g["pair"]) == list(plan[job]["pair"]),
                "wrong assignment",
            )
            for br in g["branches"]:
                if "winner" not in br["end"]:
                    continue
                e = panel["rows"][k]
                r = g["rows"][e["index"]]
                blob = bytes.fromhex(r["x"])
                check(
                    (job, seed, r["actor"], r["turn"], r["base"], br["other"])
                    == tuple(
                        e[z] for z in ("job", "seed", "seat", "turn", "base", "other")
                    )
                    and e["observation"] == ids[k] == sha(blob),
                    "wrong root",
                )
                check(
                    r == br["rows"][0]
                    and br["base"] == r["base"]
                    and tuple(slots[k])
                    == (e["seat"], blob[3] + e["base"], blob[3] + e["other"]),
                    "wrong choice",
                )
                previous, ctx = prefix(g["rows"][: e["index"]], r)
                check(previous < e["index"], "not prior")
                matched.append((e["index"], previous, ctx, target_status(r)))
                k += 1
    check(k == len(ids), "missing menus")
    return ids, matched


def encode(models, matched):
    idx = np.array([i for i, m in enumerate(matched) if m[2]], int)
    meta = np.asarray(
        [[now, prior, c[4] if c else 0, status] for now, prior, c, status in matched],
        np.int32,
    )
    records = [matched[i][2] for i in idx]
    aligned = np.full((len(matched), 2), -1, np.int32)
    tokens = np.full(len(matched), "", dtype="U64")
    for i, c in zip(idx, records, strict=True):
        aligned[i] = c[2:4]
        tokens[i] = sha(c[0])
    result = dict(meta=meta, prior_ids=tokens, prior_slots=aligned)
    for k, net in models.items():
        out = np.zeros((len(matched), 2, 128), np.float32)
        for seat in (0, 1):
            subset = [int(i) for i in idx if matched[i][2][1] == seat]
            for start in range(0, len(subset), 32):
                ids = subset[start : start + 32]
                scores = forward(net, [matched[i][2][:4] for i in ids])
                out[ids] = scores["delta"][:, 1:]
        check(np.isfinite(out).all(), "invalid prediction")
        result[k] = out
    return result


def validate(cache, sig):
    meta = cache["meta"]
    check(
        str(cache["plan"]) == sig and meta.shape == (len(cache["ids"]), 4),
        "changed configuration",
    )
    take = meta[:, 2] > 0
    check(
        np.isin(meta[:, 2], [0, 1, 2, 3]).all()
        and np.isin(meta[:, 3], [0, 1, 2]).all(),
        "bad action",
    )
    check(
        (meta[:, 0] > meta[:, 1]).all()
        and np.array_equal(meta[:, 1] >= 0, take)
        and np.array_equal(cache["prior_ids"] != "", take),
        "future or missing row",
    )
    check(
        (cache["prior_slots"][take] >= 0).all()
        and (cache["prior_slots"][~take] == -1).all(),
        "incorrect previous choice",
    )
    for arm in ARMS:
        x = cache[arm]
        check(
            x.shape == (len(meta), 2, 128)
            and np.isfinite(x).all()
            and not x[~take].any(),
            "invalid prior vectors",
        )


def run(a, register=False):
    torch.set_num_threads(1)
    out, v, raw, archive = build(a)
    if register:
        return
    sig = digest(out / "settings.json")
    models = {k: CardPlayer(None, a / MODELS[k] / "model.pt").net for k in ARMS}
    plan = jobs(0)
    start = time.process_time()
    files = {}
    counts = Counter()
    for j in range(FIRST, LIMIT):
        p = out / f"{j:03}.npz"
        if not p.exists():
            ids, matched = shard(a, j, v, raw, archive, plan)
            arrays = encode(models, matched)
            with p.with_suffix(".tmp").open("wb") as f:
                np.savez(f, plan=sig, ids=ids, **arrays)
            p.with_suffix(".tmp").replace(p)
        with np.load(p, allow_pickle=False) as z:
            validate(z, sig)
            m = z["meta"]
        files[p.name] = digest(p)
        counts.update(
            decisions=len(m),
            remembered=int((m[:, 2] > 0).sum()),
            targets=int((m[:, 3] > 0).sum()),
            missing=int((m[:, 3] == 1).sum()),
            after_cast=int(((m[:, 2] == 2) & (m[:, 3] == 1)).sum()),
        )
        print(j, dict(counts), round(time.process_time() - start, 3), flush=True)
    check(counts["decisions"] == 5226, "missing decisions")
    result = out / "result.json"
    data = dict(plan=sig, files=files, counts=dict(counts))
    if result.exists():
        check(load(result) == data, "changed output")
    else:
        result.write_text(json.dumps(data, sort_keys=True, indent=2))


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--register-only" in sys.argv)
