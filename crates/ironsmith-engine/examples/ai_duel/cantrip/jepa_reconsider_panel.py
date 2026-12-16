"""Measure declined paired recommendations on development games, preserving their exact prefix."""

from collections import Counter
import argparse, json, resource, time
from pathlib import Path

import numpy as np
import torch

from jepa_campaign import settings
from jepa_campaign_report import audit
from jepa_features import digest
from jepa_match import partial
from jepa_missed import replay, classify
from jepa_pivotal_data import check
from jepa_reconsider import (
    options,
    observe,
    load_models,
    predict,
    decide,
    SUPPORT,
    SOURCES,
)
from jepa_worlds import read, save, manifest, Host, MODE, fingerprint

HERE = Path(__file__).resolve().parent


def load(f):
    return json.loads(f.read_text())


def cpu():
    child = resource.getrusage(resource.RUSAGE_CHILDREN)
    return time.process_time() + child.ru_utime + child.ru_stime


def tasks(a):
    src = a / "resources-segments"
    panel = settings("development")
    spec = a / "dev/settings.json"
    source = load(src / "settings.json")
    check(
        panel == load(spec)
        and len(panel["games"]) == 48
        and source["schedule"] == digest(spec)
        and source["cfg"]["profile"] == "resources"
        and source["cfg"]["segments"],
        "wrong development player",
    )
    hashes = {}
    result = []
    for i, g in enumerate(panel["games"]):
        for s in (0, 1):
            f = src / f"{i:03}-{s}.json.gz"
            hashes[f.name] = digest(f)
            d = read(f)
            audit(d, g, s)
            for p in d["probes"]:
                moves = options(p)
                if moves:
                    idx = p["index"]
                    n = sum(m["index"] < idx for m in d["changes"])
                    check(
                        not any(m["index"] == idx for m in d["changes"]),
                        "already intervened",
                    )
                    tag = next(
                        (k for k in ("review", "reply", "extended") if k in p), "plain"
                    )
                    case = dict(
                        key=f"{i:03}-{s}-{idx:04}",
                        deal=i,
                        seat=s,
                        index=idx,
                        turn=p["turn"],
                        ask=p["ask"],
                        base=p["chosen"],
                        observation=p["observation"],
                        prefix=n,
                        stage=tag,
                        candidates=moves,
                    )
                    result.append((case, d, p))
    return result, hashes


def register(a):
    out = a / "reconsider"
    queue, hashes = tasks(a)
    cases = [c for c, _, _ in queue]
    n = sum(len(c["candidates"]) for c in cases)
    check(
        len(queue) == len({c["key"] for c in cases}) == 121 and n == 148,
        "unexpected panel",
    )
    manifest(
        out,
        dict(
            dev=digest(a / "dev/settings.json"),
            resources=digest(a / "resources-segments/settings.json"),
            baseline=settings("development")["checksums"],
            mode=MODE,
            inputs=hashes,
            models=digest(a / "pivotal/settings.json"),
            support=SUPPORT,
            methods=list(SOURCES),
            source={p.name: digest(p) for p in sorted(HERE.glob("*.py"))},
            cases=cases,
            alternatives=n,
            selection="A declined alternative must beat v115 strictly on both successful samples and by more than 0.016 on at least one. All accepted actions remain unchanged.",
            comparison="The search-only rule takes the largest mean gain. A model may take only a positive predicted alternative and chooses the highest predicted gain. Break ties in search rank order.",
            primary="Total net rescues from paired outcome JEPA minus its supervised twin. Both start from frozen 5.26M parents and complete 37 matched training windows. Resample the 48 development deals with both seats and all decisions grouped together.",
            limits="Actual development prefix followed by a single decision and v115 continuation. One effect per decision per method. Report unavailable comparisons separately with zero net credit. No fitting on these outcomes. Not a full-game strength estimate.",
        ),
    )
    return out, queue


class Capture:
    def __init__(self, host, idx):
        self.host = host
        self.idx = idx
        self.seen = -1
        self.view = None

    def ask(self, *cmd):
        r = self.host.ask(*cmd)
        self.seen += 1
        if self.seen == self.idx and "x" in r:
            self.view = observe(r)
        return r


def control(a, out, c, d):
    i, s, n = c["deal"], c["seat"], c["prefix"]
    g = d["matchup"]
    if not n:
        ref = read(a / "dev" / f"{i:03}.json.gz")
        check(ref["game"] == g, "wrong teacher")
        return ref["end"]
    if n == len(d["changes"]):
        return d["end"]
    # All decisions after the same preceding interventions have one teacher finish.
    path = out / "base" / f"{i:03}-{s}-{n}.json.gz"
    if not path.exists():
        save(path, dict(game=g, seat=s, moves=d["changes"][:n], end=partial(g, d, n)))
    item = read(path)
    check(
        item["game"] == g and item["seat"] == s and item["moves"] == d["changes"][:n],
        "different teacher prefix",
    )
    return item["end"]


def branch(a, out, c, d, p, plan):
    dest = out / "branches" / (c["key"] + ".json.gz")
    if not dest.exists():
        t = cpu()
        g = d["matchup"]
        alt = []
        view = None
        for cand in c["candidates"]:
            host = Host(g["file"], g["pair"], "115", MODE)
            try:
                driver = Capture(host, p["index"])
                end = replay(driver, d, p, cand["move"])
            finally:
                host.close()
            check(
                driver.view is not None and (view is None or view == driver.view),
                "diverged before intervention",
            )
            view = driver.view
            alt.append(dict(move=cand["move"], end=end))
        actual = control(a, out, c, d)
        save(
            dest,
            dict(
                plan=plan,
                case=c,
                view=view,
                base=actual,
                alt=alt,
                cpu=round(cpu() - t, 5),
            ),
        )
    r = read(dest)
    check(
        r["plan"] == plan
        and r["case"] == c
        and [m["move"] for m in r["alt"]] == [s["move"] for s in c["candidates"]]
        and r["view"]["actor"] == c["seat"]
        and fingerprint(r["view"]) == c["observation"]
        and all(r["view"][k] == c[k] for k in ("ask", "turn", "base")),
        "wrong intervention",
    )
    return r


def ballot(models, c, row):
    vote = {"search": dict(move=decide(c["candidates"]))}
    for k, net in models.items():
        pred = predict(net, row, c["candidates"], k.startswith("warm_"))
        vote[k] = dict(move=decide(c["candidates"], pred["scores"]), **pred)
    return vote


def summary(rows, methods):
    # Decision counts are additive inside deals. Retain the 48 scheduled deals,
    # including every deal without a close recommendation.
    draws = np.random.default_rng(143392).integers(48, size=(10000, 48))

    def interval(x):
        return np.quantile(x[draws].sum(1), [0.025, 0.975]).tolist()

    counts = {}
    totals = {}
    for k in methods:
        selected = [r for r in rows if r["vote"][k] is not None]
        result = Counter()
        deals = set()
        games = set()
        bydeal = np.zeros(48, int)
        for r in selected:
            value = r["effect"][str(r["vote"][k])]
            result[value] += 1
            if value == "rescue":
                deals.add(r["deal"])
                games.add((r["deal"], r["seat"]))
            bydeal[r["deal"]] += int(value == "rescue") - int(value == "harm")
        counts[k] = dict(
            changes=len(selected),
            outcomes=dict(result),
            net=int(bydeal.sum()),
            interval95=interval(bydeal),
            rescued_deals=len(deals),
            rescued_games=len(games),
        )
        totals[k] = bydeal
    contrasts = {}
    for k, v in totals.items():
        opposite = "warm_control" if k == "warm_jepa" else "control"
        for other in ("search", opposite):
            if other not in totals or other == k or k == "search":
                continue
            x = v - totals[other]
            contrasts[k + "-" + other] = dict(
                net=int(x.sum()),
                interval95=interval(x),
                disagreements=sum(r["vote"][k] != r["vote"][other] for r in rows),
            )
    return dict(methods=counts, differences=contrasts)


def result(out, cases, final):
    name = "final" if final else "warm"
    plan = digest(out / "settings.json")
    manifest_path = out / name / "settings.json"
    lock = load(manifest_path)
    check(lock["plan"] == plan, "ballot belongs to another panel")
    rows = []
    for c in cases:
        k = c["key"]
        path = out / "branches" / (k + ".json.gz")
        check(digest(path) == lock["branches"][k], "branch changed after lock")
        r = read(path)
        v = lock["votes"][k]
        check(r["case"] == c and r["plan"] == plan, "different intervention")
        effect = {
            str(a["move"]): classify(c["seat"], r["base"], a["end"]) for a in r["alt"]
        }
        rows.append(
            dict(
                deal=c["deal"],
                seat=c["seat"],
                key=k,
                stage=c["stage"],
                effect=effect,
                vote={m: e["move"] for m, e in v.items()},
            )
        )
    methods = ["search", *lock["models"]]
    report = summary(rows, methods)
    by_stage = {}
    for stage in sorted({r["stage"] for r in rows}):
        subset = [r for r in rows if r["stage"] == stage]
        by_stage[stage] = dict(decisions=len(subset), **summary(subset, methods))
    actual = Counter(v for r in rows for v in r["effect"].values())
    manifest(
        out / name / "report",
        dict(
            lock=digest(manifest_path),
            effects=dict(actual),
            by_stage=by_stage,
            rows=rows,
            **report,
        ),
    )
    print(name, actual, report, flush=True)


def run(a, register_only=False, follow=False):
    torch.set_num_threads(1)
    out = a / "reconsider"
    check(register_only or (out / "settings.json").exists(), "register first")
    out, queue = register(a)
    plan = digest(out / "settings.json")
    print(plan, len(queue), "decisions", flush=True)
    if register_only:
        return
    for folder in ("base", "branches"):
        (out / folder).mkdir(exist_ok=True)
    for final in (False, True):
        if final:
            while not (a / "pivotal/complete/settings.json").is_file():
                if not follow:
                    return
                time.sleep(60)
        models, hashes = load_models(a, final)
        name = "final" if final else "warm"
        votes = {}
        branches = {}
        for n, (c, d, p) in enumerate(queue):
            r = branch(a, out, c, d, p, plan)
            votes[c["key"]] = ballot(models, c, r["view"])
            branches[c["key"]] = digest(out / "branches" / (c["key"] + ".json.gz"))
            print(name, n + 1, c["key"], len(c["candidates"]), r["cpu"], flush=True)
        manifest(
            out / name, dict(plan=plan, models=hashes, branches=branches, votes=votes)
        )
        result(out, [c for c, _, _ in queue], final)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--register-only", action="store_true")
    parser.add_argument("--follow", action="store_true")
    args = parser.parse_args()
    run(args.root, args.register_only, args.follow)
