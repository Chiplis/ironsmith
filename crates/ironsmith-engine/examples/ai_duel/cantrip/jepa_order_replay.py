"""Independently verify paired five-turn search records without tallying winners."""

import gzip, hashlib, json, math, random, sys
from pathlib import Path

STOP = {
    "face-down public zone",
    "unordered known library group",
    "public count mismatch",
    "revealed hand",
    "long priority window",
}
ARMS = ("symmetric", "original")


def ok(value, why):
    if not value:
        raise ValueError(why)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def forecast(trace, w, n):
    paths, ends = trace["x"], trace["end"]
    d = len(paths[0])
    ok(
        len(paths) == len(ends) == len(trace["work"]) == n
        and 1 <= d <= 5
        and (d == 5) == (trace["stopped"] is None),
        "shape",
    )
    for path, t in zip(paths, ends):
        ok(
            len(path) == len(t) == d and all(type(terminal) is bool for terminal in t),
            "invalid time",
        )
        for i, row in enumerate(path):
            ok(len(row) == 3 and all(0 <= p <= 1 for p in row), "forecast range")
            if t[i]:
                ok(
                    len(set(row)) == 1
                    and row[0] in {0, 0.5, 1}
                    and all(t[i:])
                    and all(u == row for u in path[i:]),
                    "terminal changed",
                )
    if d < 5:
        h = min(2, d - 1)
        if any(t[h] for t in ends):
            return [path[h][0] for path in paths]
        return [(path[h][0] + path[0][0]) / 2 for path in paths]
    indices = [4] if any(t[-1] for t in ends) else range(5)
    terms = [(i, j, math.exp(w[i][j])) for i in indices for j in range(3)]
    denom = math.fsum(a for i, j, a in terms)
    return [
        path[-1][0] if t[-1] else math.fsum(path[i][j] * a for i, j, a in terms) / denom
        for path, t in zip(paths, ends)
    ]


def verify(p, arm, w):
    moves = p["choices"]
    n = len(moves)
    ok(
        2 <= n <= 12
        and len(set(moves)) == n
        and 1 <= len(p["trials"]) <= 4
        and arm in ARMS,
        "menu",
    )
    gen = random.Random("turn-v1:" + p["observation"])
    good = []
    done = False
    error = 0.0
    for k, t in enumerate(p["trials"], 1):
        ok(not done and gen.getrandbits(56) == t["salt"], "draw order")
        if "error" in t:
            ok(set(t) == {"salt", "error"}, "failed draw")
            done = t["error"] in STOP or k == 4
            continue
        saved = t["values"]
        computed = forecast(t["trace"], w, n)
        ok(len(saved) == n and all(0 <= x <= 1 for x in saved), "value range")
        error = max(error, max(abs(x - y) for x, y in zip(saved, computed)))
        ok(error <= 1e-10, "rerating error")
        # Use the checked native floats for exact ties and threshold comparisons.
        good.append([x - saved[0] for x in saved])
        floor = -0.01 if arm == "symmetric" else 0.016
        done = len(good) == 2 or k == 4 or max(good[0][1:]) < floor
    ok(done, "early stop")
    best, choice = 0.0, 0
    if len(good) == 2:
        for i in range(1, n):
            u, v = good[0][i], good[1][i]
            if min(u, v) >= -0.01 and (u + v) / 2 > best:
                best, choice = (u + v) / 2, i
    ok(p["chosen"] == moves[choice if best >= 0.032 else 0], "unexpected action")
    return error, len(good), n * len(good)


def shared(record):
    a, b = [record["games"][k]["probes"] for k in ARMS]
    count = 0
    split = None
    for p, q in zip(a, b):
        ok(
            all(
                p[k] == q[k]
                for k in (
                    "index",
                    "turn",
                    "ask",
                    "observation",
                    "choices",
                    "names",
                    "hand_history",
                )
            ),
            "different input",
        )
        m = len(q["trials"])
        ok(q["trials"] == p["trials"][:m], "different hidden draws")
        count += m
        if p["chosen"] != q["chosen"]:
            split = q["index"]
            break
    ok(split is not None or len(a) == len(b), "unequal common trajectory")
    ok(
        (count, split) == (record["shared_draws"], record["first_difference"]),
        "wrong divergence",
    )
    expected = [
        arm
        for arm in (ARMS if split is not None else ARMS[:1])
        if "error" not in record["games"][arm]["end"]
    ]
    ok(record["verified"] == expected, "missing native replay")
    return count


def inspect(path, plan, w):
    with gzip.open(path, "rt") as f:
        r = json.load(f)
    ok(r["plan"] == plan, "policy changed")
    common = shared(r)
    error = 0.0
    draws = values = decisions = 0
    for arm in ARMS:
        probes = r["games"][arm]["probes"]
        ok(
            len(probes) <= 64
            and all(p["index"] < q["index"] for p, q in zip(probes, probes[1:])),
            "probe order",
        )
        for p in probes:
            e, d, n = verify(p, arm, w)
            error = max(error, e)
            draws += d
            values += n
            decisions += 1
    return dict(
        file=path.name,
        digest=sha(path),
        shared_attempts=common,
        decisions=decisions,
        scored_draws=draws,
        values=values,
        max_error=error,
        native_replays=len(r["verified"]),
    )


def main(a):
    folder = a / "order-duels"
    settings = folder / "settings.json"
    weights = a / "path-fit-38/weights/settings.json"
    ok(
        sha(weights)
        == json.loads(settings.read_text())["inputs"][
            "path-fit-38/weights/settings.json"
        ],
        "weights",
    )
    w = json.loads(weights.read_text())["models"]["static-5"]
    ok(w["depth"] == 5 and not w["adaptive"], "wrong model")
    plan = sha(settings)
    present = (folder / "result.json").is_file()
    paths = [folder / f"{i//2:03}-{i%2}.json.gz" for i in range(96 if present else 1)]
    reports = [inspect(p, plan, w["weights"]) for p in paths]
    result = dict(
        plan=plan,
        program=sha(__file__),
        tests=sha(Path(__file__).with_name("test_jepa_order_replay.py")),
        records=reports,
    )
    out = a / ("order-replay.json" if present else "order-proof.json")
    if out.exists():
        ok(result == json.loads(out.read_text()), "different records")
    else:
        out.write_text(json.dumps(result, indent=2) + "\n")
    print(len(reports), reports[0])


if __name__ == "__main__":
    main(Path(sys.argv[1]))
