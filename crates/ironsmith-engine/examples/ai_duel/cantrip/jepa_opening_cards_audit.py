"""Independent opening fit and ballot checks. Run from the campaign training directory."""

from collections import Counter, defaultdict
from pathlib import Path
from itertools import combinations
import json, hashlib, sys, gzip
import torch
import numpy as np
from scipy.sparse import csr_matrix
from scipy.special import expit
from jepa_london import Opening


def check(ok):
    if not ok:
        raise ValueError("inconsistent opening evidence")


def audit(a):
    def load(k):
        with gzip.open(a / k) if k.endswith(".gz") else (a / k).open("rb") as fp:
            return json.load(fp)

    def sha(f):
        return hashlib.sha256(f.read_bytes()).hexdigest()

    plan = load("opening-cards/settings.json")
    for k, h in plan["external"].items():
        check(sha(Path(k)) == h)
    fit = load("opening-cards/fit/settings.json")
    weights = {k: np.array(w) for k, w in fit["heads"].items()}
    src = json.loads(Path("train.json").read_bytes())
    decks = [list(Counter(d["main"]).elements()) for d in src["decks"]]
    table = (
        torch.load("v125-64.pt", map_location="cpu", weights_only=True)["net"]["table"][
            1:
        ]
        .numpy()
        .astype(float)
    )
    table -= table.mean(axis=0)
    table /= np.sqrt((table * table).sum(1))[:, None]
    ids = json.loads(Path("names.json").read_bytes())
    ids = [(k,) for k in ids]
    perm = np.random.default_rng(261233).permutation(len(ids))
    tr = sorted({(k,) for i in fit["lists"] for k in decks[i]})
    keys = sorted(
        set(tr) | {z for i in fit["lists"] for z in combinations(sorted(decks[i]), 2)}
    )
    check(len(keys) == 9759 and len(tr) == 473)

    def features(g):
        h = sorted(g)
        return Counter([(card,) for card in h] + list(combinations(h, 2)))

    # Enumerate all physical card pairs, including two copies of one name.
    expected = {}

    def hand(i, v):
        if v["redraw"]:
            return {}
        if i not in expected:
            expected[i] = {
                k: n * (7 / 60 if len(k) == 1 else 42 / (60 * 59))
                for k, n in features(decks[i]).items()
            }
        h = features(v["hand"])
        check(set(h) <= set(expected[i]))
        return {
            k: (h[k] - n) / (1 if len(k) == 1 else np.sqrt(6))
            for k, n in expected[i].items()
        }

    def matrix(rows, basis):
        rr, cc, dd = [], [], []
        idx = {k: j for j, k in enumerate(basis)}
        for i, row in enumerate(rows):
            for k, v in row.items():
                if k in idx:
                    rr.append(i)
                    cc.append(idx[k])
                    dd.append(v)
        return csr_matrix((dd, (rr, cc)), shape=(len(rows), len(idx)))

    def project(x):
        common = matrix(x, ids)
        return dict(
            text=common @ table,
            permuted=common @ table[perm],
            name=matrix(x, tr),
            pair=matrix(x, keys),
        )

    labels = load("london-study/heads/settings.json")["heads"]["roles"]["weights"]
    enc = Opening(src["cards"])

    def compute(x, prior):
        z = project(x)
        return {"roles": prior, **{k: prior + m @ weights[k] for k, m in z.items()}}, z

    def opening(i, j, offer):
        return (
            enc.encode(offer, src["decks"][i]["main"], src["decks"][j]["main"])["roles"]
            @ labels
        )

    lookup = {}
    for k, h in load("sevens/result.json")["files"].items():
        check(sha(a / "sevens" / k) == h)
        for row in load("sevens/" + k)["record"]["games"]:
            check(row["seed"] not in lookup)
            lookup[row["seed"]] = [v["initial"] for v in row["seats"]]
    evidence = load("opening-cards/evaluation/settings.json")
    with np.load(a / "london-study/games.npz") as data:
        for part in ("fit", "check"):
            fields = {
                k: data[part + "_" + k]
                for k in ("roles", "winner", "group", "order", "seed")
            }
            rows = []
            ids_by_list = defaultdict(list)
            for j, s in enumerate(fields["seed"]):
                order = fields["order"][j]
                for seat, offer in enumerate(lookup[int(s)]):
                    check(seat == offer["actor"])
                    rows.append(hand(order[seat], offer))
                ids_by_list[tuple(order)].append(j)
            prior = (fields["roles"] @ labels).flatten()
            score, z = compute(rows, prior)
            # Always put seat zero's winning deal first.
            pairs = [
                (w, l)
                for indices in ids_by_list.values()
                for w in indices
                for l in indices
                if fields["winner"][w] == 1 and fields["winner"][l] == 0
            ]
            w, l = np.array(pairs).T
            check(len(pairs) == (1150 if part == "fit" else 1707))
            errors = {}
            for k, v in score.items():
                diff = v.reshape(-1, 2)[w] - v.reshape(-1, 2)[l]
                if part == "fit" and k != "roles":
                    g = expit(diff[:, 1] - diff[:, 0])
                    r = np.zeros(len(rows))
                    for seat in (0, 1):
                        np.add.at(r, 2 * w + seat, g * (2 * seat - 1))
                        np.add.at(r, 2 * l + seat, -g * (2 * seat - 1))
                    gradient = z[k].T @ r + 180 * weights[k]
                    errors[k] = float(np.abs(gradient).max())
                    check(errors[k] < 1e-4)
                if part == "check":
                    loss = np.logaddexp(0, diff * [-1, 1]).mean()
                    claim = evidence["methods"][k]
                    check(
                        abs(loss - claim["log_loss"]) < 1e-12
                        and int((v < -0.15).sum()) == claim["extra_redraws"]
                    )
                    errors[k] = round(float(loss), 6)
            print(part, len(pairs), errors, flush=True)
    pref = load("opening-fresh/votes/settings.json")
    schedule = load("opening-fresh/settings.json")
    check(pref["plan"] == sha(a / "opening-fresh/settings.json"))
    fresh = []
    offsets = []
    seeds = set()
    for j, job in enumerate(schedule["games"]):
        check(not set(job["pair"]) & set(fit["lists"]))
        f = f"{j:02}.json.gz"
        check(sha(a / "opening-fresh/deals" / f) == pref["files"][f])
        offers = load("opening-fresh/deals/" + f)
        check(offers["job"] == job)
        for seed, hands in zip(job["seeds"], offers["offers"], strict=True):
            check(seed not in lookup and seed not in seeds)
            seeds.add(seed)
            for s, info in enumerate(hands):
                q = pref["offers"][len(fresh)]
                check(
                    info == q["info"]
                    and info["actor"] == s
                    and q["group"] == j
                    and q["seed"] == seed
                )
                order = job["pair"] if s == (seed % 2) else job["pair"][::-1]
                fresh.append(hand(order[0], info))
                offsets.append(opening(*order, info))
    forecasts, _ = compute(fresh, np.array(offsets))
    for i, q in enumerate(pref["offers"]):
        check([k for k in schedule["arms"] if forecasts[k][i] < -0.15] == q["request"])
        check(
            all(abs(q["scores"][k] - forecasts[k][i]) < 1e-12 for k in schedule["arms"])
        )
    check(len(fresh) == 1152 and len(seeds) == 576)
    print(
        "Verified all public decisions",
        len(fresh),
        Counter(k for x in pref["offers"] for k in x["request"]),
        flush=True,
    )
    dev = load("opening-cards/dev/settings.json")
    out = load("opening-text-dev/comparison/settings.json")
    check([i for i, v in enumerate(dev["scores"]["text"]) if v < -0.15] == [16, 38, 64])
    for path, h in out["files"].items():
        check(sha(a / path) == h)
        r = load(path)
        if path.startswith("london-dev/"):
            r = r["played"]
        data = r["game"]
        check(
            data["prompts"] == r["replay"]["prompts"]
            and all(
                r["replay"]["end"].get(k) == data["end"].get(k)
                for k in ("winner", "life", "turn", "error")
            )
        )
    check(len(out["files"]) == 3)
    print("Verified the three development replay records")


if __name__ == "__main__":
    torch.set_num_threads(1)
    audit(Path(sys.argv[1]))
