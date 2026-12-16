"""Can a class of changes beat the teacher on other matchups and shuffled deals?"""

from pathlib import Path
from collections import defaultdict, Counter
import sys, json, hashlib
import numpy as np
from jepa_features import digest, unpack, BATTLE, STACK
from jepa_deltas import jobs
from jepa_frontier import check, load
from jepa_worlds import save, manifest, read
from jepa_intent import role
from jepa_curve import land
from jepa_land_payment import shock

HERE = Path(__file__).resolve().parent
SEED = 261229
FORWARD = list(range(38))
REVERSE = list(range(50, 87))
ARMS = ("family", "context", "combined")
ASK = {
    1: "priority",
    4: "pick",
    5: "target",
    6: "mode",
    10: "may",
    17: "attack",
    19: "block",
    8: "number",
}
TOK = {
    2: "done",
    3: "pass",
    11: "pick",
    12: "mode",
    13: "yes",
    14: "no",
    19: "stay",
    20: "attack",
    21: "open",
    22: "block",
}
ACTIONS = {1: "land", 2: "cast", 3: "activate"}


def categories(raw, seat, b, o, texts):
    """Use the current menu only, with card names reduced to public functions."""
    check(
        raw[0] == 4
        and not raw[5]
        and seat in (0, 1)
        and raw[3] <= min(b, o) <= max(b, o) < raw[2]
        and b != o,
        "invalid alternatives",
    )
    d = unpack([raw])
    k, c, n, p, ids = (d[j][0] for j in ("kind", "cats", "nums", "ptrs", "card"))
    check(
        n[seat + 1, 18] == 1
        and n[2 - seat, 18] == 0
        and d["legal"][0, b]
        and d["legal"][0, o],
        "wrong perspective",
    )
    ask = ASK.get(int(c[0, 4]), "other")

    def card(j):
        if j == 255 or not ids[j]:
            return "?"
        t = texts[ids[j]]
        return (
            "shock" if shock(t) else "land" if land(t) else role(t.lower()) or "other"
        )

    def action(i):
        token = TOK.get(int(c[i, 7]), "other")
        j = int(p[i, 0])
        if ask == "priority":
            a = ACTIONS.get(int(c[i, 8]), token)
            return a, a if j == 255 else a + "/" + card(j)
        if ask in ("target", "pick") and j != 255:
            side = "self" if c[j, 2] == 1 else "enemy" if c[j, 2] == 2 else "other"
            if k[j] == 2:
                return side + "-player", side + "-player"
            return side + "-card", side + "/" + str(int(c[j, 0])) + "/" + card(j)
        if ask in ("attack", "block") and j != 255:
            return token, token + ("/big" if n[j, 0] * 8 >= 3 else "/small")
        if ask == "mode":
            return token, str(min(i - raw[3], 3))
        return token, token

    x, y = action(b), action(o)
    family = " ".join([ask, x[0], y[0]])
    if ask == "priority":
        own = n[1 + seat, 19] > 0
        response = ((k == 3) & (c[:, 0] == STACK) & (c[:, 2] == 2)).any()
        timing = (
            "response"
            if response
            else "main" if own and c[0, 3] in (4, 10) else "own" if own else "opponent"
        )
    elif ask in ("attack", "block"):
        foe = (
            (k == 3)
            & (c[:, 0] == BATTLE)
            & (c[:, 2] == 2)
            & (n[:, 5] > 0)
            & (n[:, 76] == 0)
        )
        timing = "opposed" if foe.any() else "clear"
    else:
        timing = card(int(p[0, 3]))
    return family, " ".join([family, timing, x[1], y[1]])


def recommend(values):
    n, win, loss, distinct = values
    net = win - loss
    return (
        distinct >= 3
        and net >= 3
        and net * net >= win + loss + 2
        and net * 50 >= n + 32
    )


def votes(rows):
    # Remove all forward evidence about the matchup being scored, even when
    # its shuffles have disjoint seed ranges. A category needs three groups.
    stats = {
        key: defaultdict(lambda: defaultdict(Counter)) for key in ("family", "context")
    }
    for row in rows:
        for key, d in stats.items():
            d[row[key]][row["pair"]][row["delta"]] += 1

    def decide(item):
        answer = {}
        for k, d in stats.items():
            groups = d.get(item[k], {})
            train = [counts for pair, counts in groups.items() if pair != item["pair"]]
            win = sum(b[1] for b in train)
            loss = sum(b[-1] for b in train)
            values = (
                win + loss + sum(b[0] for b in train),
                win,
                loss,
                sum(b[1] > 0 for b in train),
            )
            answer[k] = bool(recommend(values))
        answer["combined"] = answer["family"] or answer["context"]
        return answer

    return decide


def register(a):
    out = a / "class-transfer"
    plan = jobs(0)
    paired = load(a / "land-payment/votes/settings.json")["card-data-0"]["files"]
    check(
        set(paired) == {f"{i:03}.npz" for i in FORWARD + REVERSE}
        and plan == load(a / "boundaries/settings.json")["jobs"],
        "unexpected input",
    )
    sets = [
        {tuple(sorted(j["pair"])) for i, j in enumerate(plan) if i // 8 in seq}
        for seq in (FORWARD, REVERSE)
    ]
    check(
        len(sets[0]) == 304 and len(sets[1]) == 296 and sets[1] <= sets[0],
        "bad reverse panel",
    )
    manifest(
        out,
        dict(
            seed=SEED,
            forward=FORWARD,
            reverse=REVERSE,
            schedule=digest(a / "boundaries/settings.json"),
            archive=digest(a / "land-payment/votes/settings.json"),
            files=paired,
            inputs={f: digest(f) for f in ("names.json", "texts.json", "train.json")},
            code={
                k: digest(HERE / k)
                for k in ("jepa_class_transfer.py", "test_jepa_class_transfer.py")
            },
            dependencies={
                k: digest(a / k)
                for k in (
                    "v90/jepa_intent.py",
                    "v125/jepa_land_payment.py",
                    "v90/jepa_curve.py",
                    "v90/jepa_features.py",
                    "v90/jepa_deltas.py",
                    "v90/jepa_worlds.py",
                )
            },
            rule="Family and context each need rescues on three different other matchups, net at least three, net squared at least changes plus two and a net rate of 2% after adding 32 ties. Combined accepts either.",
            scope="Post hoc study within training data. Fit on forward matchups, excluding all earlier results of each reverse matchup from its own prediction. Use reversed scheduling and new shuffles. Multiple moves may share one outcome. This does not estimate playing strength or provide independent model validation.",
            primary="Combined net outright wins per 100 offered alternatives on reverse, including abstentions, 10000 bootstrap draws over unordered matchups. Secondary family and context. Retain all 296 scheduled reverse matchups. No refitting inside uncertainty draws.",
        ),
    )
    return out, plan, paired


def extract(a, out, plan, files):
    db = load(Path("texts.json"))
    texts = [""] + [db.get(t, "") for t in load(Path("names.json"))]
    for i in FORWARD + REVERSE:
        f = a / f"card-data-0/{i:03}.npz"
        dest = out / f"{i:03}.json.gz"
        source = files[f.name]
        if dest.exists():
            d = read(dest)
            check(
                d["plan"] == digest(out / "settings.json") and d["source"] == source,
                "wrong shard",
            )
            continue
        with f.open("rb") as stream:
            check(
                hashlib.file_digest(stream, "sha256").hexdigest() == source,
                "changed archive",
            )
        mapping = {s: k for k in range(8 * i, 8 * i + 8) for s in plan[k]["seeds"]}
        with np.load(f, allow_pickle=False) as z:
            b, off, e = z["blob"], z["offsets"], z["examples"]
            paired = np.flatnonzero(e["action"] != e["base"])
            check(
                len(paired) == json.loads(str(z["meta"]))["counts"]["pairs"],
                "wrong pair count",
            )
            rows = []
            for j in paired:
                r = e[j]
                state = int(r["state"])
                raw = b[off[state] : off[state + 1]].tobytes()
                seat, seed, base, alt = (
                    int(r[k]) for k in ("seat", "deal", "base", "action")
                )
                job = mapping[seed]
                family, context = categories(raw, seat, base, alt, texts)
                rows.append(
                    dict(
                        seed=seed,
                        seat=seat,
                        turn=int(r["turn"]),
                        job=job,
                        pair=job % 396,
                        index=int(j),
                        observation=hashlib.sha256(raw).hexdigest(),
                        base=base - raw[3],
                        alt=alt - raw[3],
                        family=family,
                        context=context,
                        delta=int(r["winner"] == 1) - int(r["teacher"] == 1),
                    )
                )
        save(dest, dict(plan=digest(out / "settings.json"), source=source, rows=rows))
        if i % 5 == 0:
            print("read", i, len(rows), flush=True)


def collect(rows, salt):
    # Include scheduled matchup groups with no successful alternatives.
    group = np.array([r["pair"] - 4 for r in rows])
    check(group.min() >= 0 and group.max() < 296, "wrong group")
    n = np.bincount(group, minlength=296)
    b = np.random.default_rng(salt).integers(296, size=(10000, 296))
    denominator = n[b].sum(1)

    def score(key):
        d = np.array([r["delta"] if r[key] else 0 for r in rows])
        totals = np.bincount(group, weights=d, minlength=296)
        boot = 100 * totals[b].sum(1) / denominator
        return dict(
            changes=sum(r[key] for r in rows),
            rescues=int((d > 0).sum()),
            harms=int((d < 0).sum()),
            deals_saved=len({r["seed"] for r in rows if r["delta"] > 0 and r[key]}),
            deals_lost=len({r["seed"] for r in rows if r["delta"] < 0 and r[key]}),
            net100=100 * float(d.mean()),
            interval95=np.quantile(boot, [0.025, 0.975]).tolist(),
        )

    return {
        k: score(k) for k in ("use_family", "use_context", "use_combined", "any_move")
    }


def run(a):
    out, plan, files = register(a)
    extract(a, out, plan, files)

    def read_rows(order):
        return [r for i in order for r in read(out / f"{i:03}.json.gz")["rows"]]

    tr = read_rows(FORWARD)
    validation = read_rows(REVERSE)
    check(
        len(tr) == 6603
        and len(validation) == 6364
        and len({(r["seed"], r["turn"]) for r in tr + validation}) == 12967,
        "unexpected counts",
    )
    predict = votes(tr)
    for r in validation:
        result = predict({k: r[k] for k in ("pair", "family", "context")})
        r.update({"use_" + k: v for k, v in result.items()})
        r["any_move"] = True
    counts = collect(validation, SEED)
    groups = {}
    for name in sorted({r["family"] for r in validation}):
        counts_group = []
        for part in (tr, validation, [r for r in validation if r["use_combined"]]):
            subset = [r["delta"] for r in part if r["family"] == name]
            counts_group.append([len(subset), subset.count(1), subset.count(-1)])
        groups[name] = counts_group
    manifest(
        out / "report",
        dict(
            config=digest(out / "settings.json"),
            files={
                f"{i:03}.json.gz": digest(out / f"{i:03}.json.gz")
                for i in FORWARD + REVERSE
            },
            training=len(tr),
            test=len(validation),
            score=counts,
            families=groups,
        ),
    )
    print(counts)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
