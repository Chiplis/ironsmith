"""Score original and symmetric five-turn votes on the fixed training panel."""

from collections import Counter
from pathlib import Path
import json, sys, time, torch, numpy as np
from jepa_frontier import check, load
from jepa_features import digest
from jepa_pool_audit import delta
from jepa_symmetric import FIVE, reuse, fixed_event
from jepa_symmetric_panel import register, validate, ARMS
from jepa_worlds import read, manifest

HERE = Path(__file__).resolve().parent


def independent(r, w):
    # Independently reconstruct score differences from stored traces, including
    # truncated paths, without using the player's voting or aggregation code.
    import random

    rng = random.Random("turn-v1:" + r["observation"])
    gaps = []
    done = False
    cost = 0
    for n, event in enumerate(r["samples"], 1):
        check(not done and event["salt"] == rng.getrandbits(56) and n <= 4, "bad order")
        if "error" in event:
            done = event["error"] in (
                "long priority window",
                "face-down public zone",
                "unordered known library group",
                "public count mismatch",
                "revealed hand",
            )
        else:
            tr = event["traces"][FIVE]
            gaps.append(delta(tr, w))
            cost += sum(tr["work"][0])
            done = len(gaps) == 2 or gaps[0] < -0.01
    yes = len(gaps) == 2 and min(gaps) >= -0.01 and sum(gaps) >= 0.064
    check(
        (done or len(r["samples"]) == 4)
        and len(gaps) == len(r["gaps"])
        and all(abs(x - y) < 1e-10 for x, y in zip(gaps, r["gaps"]))
        and cost == r["prompts"]
        and r["choice"] == r["choices"][int(yes)]
        and (r["status"] == "change") == yes,
        "independent score or move differs",
    )
    return gaps


def preferences(gaps):
    two = len(gaps) == 2 and min(gaps) >= -0.01 and sum(gaps) >= 0.064
    return dict(
        original=two and gaps[0] >= 0.016,
        symmetric=two,
        first=bool(gaps and gaps[0] >= 0.032),
        strict=two and min(gaps) >= 0.016,
    )


def votes(a):
    out, cases, weights, _, rows, jobs = register(a)
    complete = load(out / "complete/settings.json")
    plan = digest(out / "settings.json")
    check(
        complete["plan"] == plan
        and sorted(complete["files"]) == [f"{i:03}.json.gz" for i in jobs],
        "incomplete cases",
    )
    result = []
    t = 0
    for i, case in enumerate(cases):
        extra = {}
        if i in jobs:
            p = out / f"{i:03}.json.gz"
            check(digest(p) == complete["files"][p.name], "changed evidence")
            data = read(p)
            validate(data, case, jobs[i], rows, weights, plan)
            t += data["seconds_cpu"]
            extra = {(r["arm"], r["id"]): r["record"] for r in data["results"]}
        for q in case["queries"]:
            k = q["id"]
            for arm in ARMS:
                old = rows[arm, k]["record"]
                item = dict(
                    arm=arm,
                    id=k,
                    turn=q["turn"],
                    seat=q["seat"],
                    deal=case["seed"],
                    eligible=q["broad"],
                )
                if q["broad"]:
                    r = extra.pop((arm, k), None)
                    extended = r is not None
                    if not extended:
                        r = reuse(old, weights)
                    gaps = independent(r, weights["fixed"]["weights"])
                    v = preferences(gaps)
                    base = old["arms"][FIVE]
                    check(
                        v["original"] == (base["status"] == "change")
                        and v["symmetric"] == (r["status"] == "change"),
                        "original or symmetric vote changed",
                    )
                    check(
                        not (v["original"] and not v["symmetric"]),
                        "nonmonotone comparison",
                    )
                    count = sum(
                        sum(fixed_event(x)["traces"][FIVE]["work"][0])
                        for x in old["samples"][: base["attempts"]]
                        if "error" not in x
                    )
                    item.update(
                        accept=v,
                        status=r["status"],
                        attempts=len(r["samples"]),
                        old_status=base["status"],
                        old_prompts=count,
                        prompts=r["prompts"],
                        extended=extended,
                        gaps=gaps,
                    )
                result.append(item)
        check(not extra, "unused new draw")
    check(len(result) == 402 and t == complete["seconds_cpu"], "invalid accounting")
    manifest(
        out / "votes",
        dict(
            complete=digest(out / "complete/settings.json"),
            analysis=digest(out / "analysis/settings.json"),
            rows=result,
        ),
    )
    return result


def paired_interval(d, keys, seed):
    groups, inv = np.unique(keys, return_inverse=True)
    sums = np.bincount(inv.reshape(-1), weights=d)
    b = np.random.default_rng(seed).choice(sums, (10000, len(groups))).sum(1)
    return np.percentile(b, [2.5, 97.5]).tolist()


def summarize(v, y, deal):
    d = v * y
    return dict(
        rescues=int((d > 0).sum()),
        harms=int((d < 0).sum()),
        net=int(d.sum()),
        rescued_deals=len(np.unique(deal[d > 0])),
        harmed_deals=len(np.unique(deal[d < 0])),
    )


def measure(rows, p):
    y = p["y"]
    group = p["group"]
    deal = p["deal"]
    check(
        len(y) == 2388
        and np.isin(y, [-1, 0, 1]).all()
        and np.count_nonzero(y) == 201
        and len(np.unique(group)) == 110
        and len(np.unique(deal)) == 406,
        "wrong denominator",
    )
    result = {}
    for arm in ARMS:
        original = [r for r in rows if r["arm"] == arm]
        check(
            sorted(r["id"] for r in original) == np.flatnonzero(y).tolist(),
            "incomplete panel",
        )
        v = {
            k: np.zeros(len(y), int)
            for k in ("original", "symmetric", "first", "strict")
        }
        selected = [r for r in original if r["eligible"]]
        check(len(selected) == 200, "shortlist changed")
        for r in original:
            i = r["id"]
            check(
                all(p[k][i] == r[k] for k in ("deal", "seat", "turn")),
                "wrong outcome key",
            )
            if r["eligible"]:
                for key, x in v.items():
                    x[i] = int(r["accept"][key])
        diff = (v["symmetric"] - v["original"]) * y
        summary = {k: summarize(x, y, deal) for k, x in v.items()}
        result[arm] = dict(
            contrast=dict(
                **summarize(v["symmetric"] - v["original"], y, deal),
                matchup95=paired_interval(diff, group, 9713),
                deal95=paired_interval(diff, deal, 9714),
            ),
            methods=summary,
            extended=sum(r["extended"] for r in selected),
            changed_deals=len(np.unique(deal[diff != 0])),
            order_sensitive=int((v["original"] - v["strict"]).sum()),
            statuses=dict(Counter(r["status"] for r in selected)),
            original_statuses=dict(Counter(r["old_status"] for r in selected)),
            scored_prompts=sum(r["prompts"] for r in selected),
            original_scored_prompts=sum(r["old_prompts"] for r in selected),
        )
    return dict(
        primary=result["history"]["contrast"],
        samplers=result,
        interventions=len(y),
        ties=int((y == 0).sum()),
        deals=len(np.unique(deal)),
        matchups=len(np.unique(group)),
    )


def run(a, follow=False, register_only=False):
    torch.set_num_threads(1)
    out = a / "symmetric"
    manifest(
        out / "analysis",
        dict(
            plan=digest(out / "settings.json"),
            code=digest(Path(__file__)),
            auditor=digest(a / "v90/jepa_pool_audit.py"),
            tests=digest(HERE / "test_jepa_symmetric_report.py"),
        ),
    )
    if register_only:
        return
    while not (out / "complete/settings.json").exists():
        if not follow:
            return
        time.sleep(60)
    items = votes(a)
    with np.load(a / "triage/predictions.npz", allow_pickle=False) as p:
        result = measure(items, p)
    baseline = load(a / "pool/result.json")
    for arm, x in result["samplers"].items():
        o = x["methods"]["original"]
        check(
            all(
                baseline["methods"][arm][k] == o[k]
                for k in ("net", "rescued_deals", "harmed_deals")
            )
            and x["original_scored_prompts"] == baseline["work"][arm],
            "baseline drift",
        )
    result.update(
        votes=digest(out / "votes/settings.json"),
        extension_cpu=load(out / "complete/settings.json")["seconds_cpu"],
    )
    path = out / "result.json"
    if path.exists():
        check(load(path) == result, "report drift")
    else:
        with path.open("x") as f:
            json.dump(result, f, indent=2)
    print(result["primary"], result["samplers"], flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]), "--follow" in sys.argv, "--register-only" in sys.argv)
