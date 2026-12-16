"""Independent scalar replay of five-turn scores, sampler votes and outcome joins."""

from pathlib import Path
import json, sys, gzip, hashlib, random, math
from collections import Counter
import numpy as np


def ok(condition):
    if not condition:
        raise ValueError("inconsistent pool evidence")


def read(path):
    with gzip.open(path) if path.suffix == ".gz" else path.open("rb") as f:
        return json.load(f)


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def delta(t, w):
    x = t["x"]
    n = len(x[0])
    ok(1 <= n <= 5 and len(x) == 2 and len(x[1]) == n)
    if n < 5:
        end = min(2, n - 1)
        diff = x[1][end][0] - x[0][end][0]
        if not any(s[end] for s in t["end"]):
            diff = (diff + x[1][0][0] - x[0][0][0]) / 2
        return diff
    indices = [4] if any(s[-1] for s in t["end"]) else range(5)
    keys = [(i, j, math.exp(w[i][j])) for i in indices for j in range(3)]
    return math.fsum((x[1][i][j] - x[0][i][j]) * a for i, j, a in keys) / math.fsum(
        a for i, j, a in keys
    )


def decode(rec, w):
    name = "static-5"
    info = rec["arms"][name]
    gen = random.Random("turn-v1:" + rec["observation"])
    values = {}
    done = False
    error = 0.0
    for count, event in enumerate(rec["samples"], 1):
        ok(not done and event["salt"] == gen.getrandbits(56))
        if "error" in event:
            done = event["error"] in (
                "long priority window",
                "face-down public zone",
                "unordered known library group",
                "public count mismatch",
                "revealed hand",
            )
        else:
            d = delta(event["traces"][name], w)
            error = max(error, abs(d - info["gaps"][len(values)]))
            values[str(event["salt"])] = d
            done = d < 0.016 or len(values) == 2
        if count == 4 or done:
            break
    ok(
        (done or count == 4)
        and count == info["attempts"]
        and error < 1e-10
        and len(values) == len(info["gaps"])
    )
    return values, error


def good(v):
    return (
        len(v) >= 2
        and min(v.values()) >= -0.01
        and math.fsum(v.values()) >= 0.032 * len(v)
    )


def points(s, w):
    ok(s in (0, 1) and w in (0, 1, None))
    return 0.5 if w is None else float(s == w)


def run(a):
    out = a / "pool"
    report = read(out / "result.json")
    plan = read(out / "settings.json")
    for f, h in plan["inputs"].items():
        ok(sha(a / f) == h)
    ok(
        sha(out / "votes/settings.json") == report["votes"]
        and sha(out / "settings.json") == report["plan"]
    )
    records = read(out / "votes/settings.json")["rows"]
    w = read(a / "path-fit-38/weights/settings.json")["models"]["static-5"]["weights"]
    cases = read(a / "resample-panel/deals/settings.json")["cases"]
    votes = {}
    errors = []
    labels = {}
    eligible = set()
    for i, c in enumerate(cases):
        name = f"{i:03}.json.gz"
        items = []
        for d in ("resample", "hand-panel"):
            p = a / d / name
            ok(sha(p) == read(a / d / "result.json")["files"][name])
            items.append(read(p)["results"])
        src = a / "card-games-0" / f"{c['file']:04}.json.gz"
        ok(sha(src) == c["sha"])
        game = read(src)[c["position"]]
        ok(game["seed"] == c["seed"] and game["pair"] == c["pair"])
        for r, d, e in zip(c["queries"], *items, strict=True):
            k = r["id"]
            seat = r["seat"]
            ok(k == d["id"] == e["id"] and k not in votes)
            observed = game["rows"][r["index"]]
            ok(hashlib.sha256(bytes.fromhex(observed["x"])).hexdigest() == r["obs"])
            (branch,) = [
                b
                for b in game["branches"]
                if b["turn"] == r["turn"]
                and b["seat"] == seat
                and b["rows"][0] == observed
                and [b["base"], b["other"]] == r["choices"]
            ]
            labels[k] = points(seat, branch["end"]["winner"]) - points(
                seat, game["end"]["winner"]
            )
            sets = []
            for obj in (d, e):
                ok(
                    obj["record"]["observation"] == r["obs"]
                    and obj["record"]["choices"] == r["choices"]
                )
                result, err = decode(obj["record"], w)
                errors.append(err)
                sets.append(result)
            u, h = sets
            union = {**u, **h}
            for shared in u.keys() & h.keys():
                union[shared] = (u[shared] + h[shared]) / 2
            v = records[str(k)]
            for title, data in [("uniform", u), ("history", h), ("paired", union)]:
                ok(
                    v[title].keys() == data.keys()
                    and all(abs(v[title][j] - data[j]) < 1e-10 for j in data)
                )
            x, y = good(u), good(h)
            votes[k] = dict(
                uniform=x,
                history=y,
                either=x or y,
                both=x and y,
                pooled=(x or y) and good(union),
            )
            ok(votes[k] == v["accept"] and v["eligible"] == r["broad"])
            if r["broad"]:
                eligible.add(k)
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as p:
        y, g = p["y"], p["group"]
    ok(
        len(y) == 2388
        and sorted(labels) == np.flatnonzero(y).tolist()
        and all(labels[k] == y[k] for k in labels)
    )
    unique = np.unique(g)
    ok(len(unique) == 110)
    gain = Counter()
    for k in eligible:
        for rule, yes in votes[k].items():
            if yes:
                gain[rule] += labels[k]
    for rule in report["methods"]:
        ok(gain[rule] == report["methods"][rule]["net"])
    totals = Counter()
    for k in eligible:
        totals[g[k]] += labels[k] * (int(votes[k]["pooled"]) - int(votes[k]["uniform"]))
    boot = np.random.default_rng(9221).choice(
        [totals[t] for t in unique], size=(5000, 110)
    )
    interval = np.percentile(boot.sum(1), [2.5, 97.5]).tolist()
    ok(
        sum(totals.values()) == report["primary"]["net"]
        and interval == report["primary"]["net95"]
    )
    result = dict(
        program=sha(__file__),
        source=sha(out / "result.json"),
        groups=len(unique),
        decisions=len(votes),
        eligible=len(eligible),
        paths=len(errors),
        max_absolute_error=max(errors),
        change=float(sum(totals.values())),
        interval=interval,
    )
    (out / "audit.json").write_text(json.dumps(result, indent=2) + "\n")
    print(result)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
