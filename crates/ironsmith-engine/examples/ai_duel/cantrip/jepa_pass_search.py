"""Cross-check activation and casting decisions against existing sampled search."""

from pathlib import Path
import sys, json, csv
import numpy as np
from jepa_frontier import load, digest, check


def summarize(y, deal, g, b):
    n = np.bincount(g, weights=y, minlength=int(b.max() + 1))
    effects = n[b].sum(1)
    return dict(
        rescues=int(sum(y == 1)),
        harms=int(sum(y == -1)),
        net=int(y.sum()),
        rescued_deals=len(set(deal[y == 1])),
        harmed_deals=len(set(deal[y == -1])),
        net95=np.quantile(effects, [0.025, 0.975]).tolist(),
    )


def run(a):
    r = load(a / "class-transfer/report/settings.json")
    files = [
        "class-transfer/report/settings.json",
        "triage/result.json",
        "triage/predictions.npz",
        "pool/result.json",
        "pool/votes/settings.json",
        "pool/audit.json",
        "resample-panel/deals/settings.json",
        "resample-panel/result.json",
        "dev/settings.json",
        "forks/settings.json",
        "forks/changes.csv",
        "forks/result.json",
    ]
    inputs = {k: digest(a / k) for k in files}
    check(
        load(a / files[1])["predictions"] == inputs[files[2]]
        and load(a / files[3])["votes"] == inputs[files[4]]
        and load(a / files[5])["source"] == inputs[files[3]]
        and load(a / files[7])["schedule"] == inputs[files[6]],
        "training panel drift",
    )
    records = {}
    for i in range(24, 38):
        f = a / f"class-transfer/{i:03}.json.gz"
        check(digest(f) == r["files"][f.name], "branch digest")
        for row in load(f)["rows"]:
            records[row["seed"], row["seat"], row["turn"]] = row
    with np.load(a / files[2], allow_pickle=False) as d:
        data = {
            k: d[k]
            for k in (
                "deal",
                "seat",
                "turn",
                "group",
                "y",
                "fixed-main_kept",
                "fixed-all_kept",
            )
        }
    deal = data["deal"]
    y = data["y"].astype(int)
    check(
        np.array_equal(y, data["y"]) and len(y) == 2388 and len(set(deal)) == 406,
        "wrong training panel",
    )
    rows = [records[q] for q in zip(deal, data["seat"], data["turn"], strict=True)]
    check(
        len({r["observation"] for r in rows}) > 0
        and len({(r["seed"], r["turn"]) for r in rows}) == len(y)
        and np.array_equal([r["delta"] for r in rows], y),
        "different endpoint",
    )
    votes = load(a / files[4])["rows"]
    case = load(a / files[6])["cases"]
    families = np.array([row["family"] for row in rows])
    keys = ["uniform", "history", "pooled"]
    keep = {k: np.zeros(len(y), bool) for k in keys}
    other = np.zeros(len(y), bool)
    seen = set()
    for s in case:
        for q in s["queries"]:
            i = q["id"]
            v = votes[str(i)]
            x = rows[i]
            check(
                i not in seen
                and y[i]
                and x["observation"] == q["obs"]
                and x["seed"] == s["seed"] == v["seed"]
                and x["seat"] == q["seat"] == v["seat"]
                and x["turn"] == q["turn"] == v["turn"]
                and [x["base"], x["alt"]] == q["choices"]
                and q["broad"] == v["eligible"],
                "different prompt",
            )
            seen.add(i)
            other[i] = not q["primary"] and q["broad"]
            if v["eligible"]:
                for k in keys:
                    keep[k][i] = v["accept"][k]
    check(
        seen == set(np.flatnonzero(y)) and len(seen) == len(votes) == 201,
        "missing swings",
    )
    _, g = np.unique(data["group"], return_inverse=True)
    check(g.max() == 109, "wrong groups")
    b = np.random.default_rng(261230).integers(110, size=(10000, 110))
    scores = {}
    for k in ("activate", "cast"):
        mask = families == ("priority pass " + k)
        section = dict(
            actions=int(mask.sum()),
            deals=len(set(deal[mask])),
            matchups=len(set(g[mask])),
        )
        for name, v in {
            "blind": np.ones(len(y), bool),
            "fixed_shortlist": data["fixed-main_kept"],
            "fixed_wide": data["fixed-all_kept"],
            **keep,
        }.items():
            gains = np.where(mask & v, y, 0)
            section[name] = summarize(gains, deal, g, b)
            if name in keys:
                section[name]["extra"] = summarize(gains * other, deal, g, b)
        scores[k] = section
    panel = load(a / files[8])
    check(
        panel["split"] == "development"
        and inputs[files[8]] == load(a / files[9])["schedule"],
        "wrong development panel",
    )
    with (a / files[10]).open() as f:
        forks = list(csv.DictReader(f))
    check(
        len(set(q["prefix"] for q in forks))
        == len(forks)
        == load(a / files[11])["unique"]
        == 1515,
        "duplicate interventions",
    )
    lookup = {game["seed"]: i for i, game in enumerate(panel["games"])}
    b = np.random.default_rng(261231).integers(48, size=(10000, 48))
    development = {}
    for action in ("ActivateAbility", "CastSpell"):
        edges = [
            e
            for e in forks
            if e["teacher"] == "Pass" and e["challenger"].split()[0] == action
        ]
        gains = np.array([int(float(e["gain"])) for e in edges])
        groups = np.array([lookup[int(e["seed"])] for e in edges])
        check(
            all(
                abs(float(e["gain"])) in (0, 1)
                and int(e["winner_after"] == e["seat"])
                - int(e["winner_before"] == e["seat"])
                == t
                for e, t in zip(edges, gains, strict=True)
            ),
            "wrong development outcome",
        )
        first = np.array([e["number"] == "1" for e in edges])
        development[action] = dict(
            moves=len(edges),
            first_moves=int(first.sum()),
            all=summarize(gains, groups, groups, b),
            first=summarize(gains * first, groups, groups, b),
        )
    data = dict(
        program=digest(Path(__file__)),
        inputs=inputs,
        training=scores,
        development=development,
        scope="Exploratory split by response to a pass. Training votes on individual sampled alternatives and 24 development players' distinct prefixes are different populations. The prefix analysis can count multiple rescues of one deal. Whole matchups or development deals are resampled. No estimate of a policy win rate.",
    )
    out = a / "pass-search.json"
    if out.exists():
        check(load(out) == data, "changed report")
    else:
        out.write_text(json.dumps(data, indent=2) + "\n")
    for key, section in scores.items():
        print(
            key,
            section["actions"],
            {
                k: (s["rescues"], s["harms"])
                for k, s in section.items()
                if isinstance(s, dict)
            },
        )
    print(development)


if __name__ == "__main__":
    run(Path(sys.argv[1]))
