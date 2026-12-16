"""Independent action-by-action recount from the packaged, unmodified search records."""

import json, hashlib, gzip, sys, zipfile
from pathlib import Path
from collections import Counter
import numpy as np

BASE = "resources-segments"


def check(ok):
    if not ok:
        raise ValueError("archive mismatch")


def resolve(rule, actions, b, models, probes, index, families):
    leader = next(iter(actions.values()))
    if len(set(actions.values())) == 1:
        return leader
    if rule == "plurality":
        return Counter(actions.values()).most_common(1)[0][0]
    if leader != b and rule != "corroborate":
        return leader
    threshold = 2 if rule in ("supplement", "corroborate") else 1
    candidates = {}
    for model in models:
        m = actions[model]
        if m == b:
            continue
        if rule not in ("supplement", "corroborate", "explore"):
            (q,) = [
                r for r in probes[model] if r["index"] == index and r["chosen"] == m
            ]
            col = q["choices"].index(m)
            vals = np.array(
                [
                    t["values"]
                    for t in q["trials"]
                    if len(t.get("values", [])) == len(q["choices"])
                ]
            )
            if len(vals) < 2 or not np.all(vals[:, col] > vals[:, 0]):
                continue
            x = vals[:, 0]
            if not {
                "behind": x.max() < 0.5,
                "average": x.mean() < 0.5,
                "deep": x.max() < 0.35,
                "ahead": x.min() > 0.5,
                "positive": True,
            }[rule]:
                continue
        candidates.setdefault(m, set()).add(families[model])
    for size in range(len(models), threshold - 1, -1):
        for m, who in candidates.items():
            if len(who) == size:
                return m
    return b if b in actions.values() else leader


def stream(rule, data, models, families):
    # Walk the clock of the game, skipping players only when they disagree.
    alive = list(models)
    calls = {k: iter(data[k]["changes"]) for k in alive}
    action = {k: next(it, None) for k, it in calls.items()}
    proposals = {k: data[k]["probes"] for k in alive}
    while any(action[k] for k in alive):
        t = min(action[k]["index"] for k in alive if action[k])
        batch = {k: action[k] for k in alive if action[k] and action[k]["index"] == t}
        check(
            len(
                set(
                    (v["base"], v["turn"], v["ask"], v["observation"])
                    for v in batch.values()
                )
            )
            == 1
        )
        b = next(iter(batch.values()))["base"]
        picks = {k: batch[k]["choice"] if k in batch else b for k in alive}
        decision = resolve(rule, picks, b, alive, proposals, t, families)
        alive = [k for k in alive if picks[k] == decision]
        check(len(alive) > 0)
        for k in alive:
            if k in batch:
                action[k] = next(calls[k], None)
    return alive[0]


def first(rule, data):
    voters = ["resources", "jepa", "control"]
    if rule == "add_jepa":
        voters.remove("control")
    if rule == "add_control":
        voters.remove("jepa")
    c = {k: data[k]["changes"] for k in voters}
    offset = 0
    while (
        all(len(v) > offset for v in c.values())
        and len({(v[offset]["index"], v[offset]["choice"]) for v in c.values()}) == 1
    ):
        offset += 1
    current = {k: m[offset] for k, m in c.items() if len(m) > offset}
    if not current:
        return "resources"
    i = min(v["index"] for v in current.values())
    base = next(v["base"] for v in current.values() if v["index"] == i)
    moves = {
        k: v["choice"] if (v := current.get(k)) and v["index"] == i else base
        for k in voters
    }
    if moves["resources"] != base and rule != "majority":
        return "resources"
    if len(voters) == 2:
        return voters[1]
    if moves["jepa"] != moves["control"]:
        return "resources"
    return "control" if rule == "agree_control" else "jepa"


def verify(a):
    load = lambda path: json.loads((a / path).read_bytes())
    configs = {
        name: load(name + "/settings.json")
        for name in ("search-risk", "first-choice", "search-vote")
    }
    records = {name: load(name + "/choices/settings.json") for name in configs}
    reports = {name: load(name + "/comparison/settings.json") for name in configs}
    for name in configs:
        check(
            reports[name]["plan"]
            == records[name]["plan"]
            == hashlib.sha256((a / name / "settings.json").read_bytes()).hexdigest()
        )
        check(
            reports[name]["choices"]
            == hashlib.sha256(
                (a / name / "choices/settings.json").read_bytes()
            ).hexdigest()
        )
    agg = {name: {rule: [] for rule in configs[name]["rules"]} for name in configs}
    base = []
    pair = []
    different = 0
    with zipfile.ZipFile(a / "campaign-evidence.zip") as z:
        panel = json.loads(z.read("dev/settings.json"))
        check(panel["split"] == "development" and len(panel["games"]) == 48)
        old = configs["search-vote"]
        medium = configs["first-choice"]
        for j in range(96):
            i, s = divmod(j, 2)
            game = panel["games"][i]

            def read(k, config):
                f = f"{k}/{i:03}-{s}.json.gz"
                blob = z.read(f)
                check(hashlib.sha256(blob).hexdigest() == config["inputs"][f])
                record = json.loads(gzip.decompress(blob))
                check(
                    record["seed"] == game["seed"]
                    and record["seat"] == s
                    and record.get("matchup", game) == game
                )
                return record

            win = lambda rec: int(
                rec["end"].get("winner") == s and "error" not in rec["end"]
            )
            cohort = {k: read(folder, medium) for k, folder in medium["arms"].items()}
            base.append(win(cohort["resources"]))
            pair.append([win(cohort[k]) for k in ("jepa", "control")])
            different += cohort["jepa"]["changes"] != cohort["control"]["changes"]
            for k in medium["rules"]:
                src = first(k, cohort)
                check(src == records["first-choice"]["games"][j][k]["chosen"])
                agg["first-choice"][k].append(win(cohort[src]))
            data = {k: read(k, old) for k in old["order"]}
            check(data[BASE] == cohort["resources"])
            for name, field, ref in [
                ("search-vote", "events", "witness"),
                ("search-risk", "records", "player"),
            ]:
                for k in configs[name]["rules"]:
                    played = stream(k, data, old["order"], old["family"])
                    check(played == records[name][field][j][k][ref])
                    agg[name][k].append(win(data[played]))
    check(sum(base) == 67 and different == 75 and np.sum(pair, 0).tolist() == [55, 58])

    def compare(y, x, claim):
        d = np.subtract(y, x)
        check(sum(y) == claim["wins"] and sum(x) == claim["reference"])
        check(
            np.count_nonzero(d == 1) == claim["gained"]
            and np.count_nonzero(d == -1) == claim["lost"]
        )
        check(np.mean(d) == claim["mean"])
        idx = np.random.default_rng(125).integers(48, size=(10000, 48))
        reps = d.reshape(48, 2).sum(1)[idx].sum(1) / 96
        check(
            np.allclose(
                np.quantile(reps, [0.025, 0.975]),
                claim["interval95"],
                rtol=0,
                atol=1e-14,
            )
        )

    compare(*np.array(pair).T, reports["first-choice"]["medium"])
    for name, arms in agg.items():
        for k, y in arms.items():
            compare(
                y,
                base,
                reports[name]["summary" if name == "first-choice" else "result"][k],
            )
        print(name, {k: sum(y) for k, y in arms.items()})


if __name__ == "__main__":
    verify(Path(sys.argv[1]))
