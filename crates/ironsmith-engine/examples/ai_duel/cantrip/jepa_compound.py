"""Development-only two-decision probes in the original v115 actor."""

import json, sys, resource, time
from pathlib import Path
from collections import Counter
import torch
from jepa_advantage import describe
from jepa_campaign import settings
from jepa_card_player import CardPlayer
from jepa_distance import ARMS, forecast, public, rank, weights
from jepa_features import digest
from jepa_frontier import load, check
from jepa_missed import classify
from jepa_worlds import Host, MODE, fingerprint, manifest, read, save

ASKS = {
    "Priority",
    "ChooseTarget",
    "ChooseCards",
    "ChooseModes",
    "May",
    "DeclareAttackers",
    "DeclareBlockers",
}


def menu(row, names):
    r = public(row)
    if r["ask"] not in ASKS:
        return []
    raw = bytes.fromhex(r["x"])
    if not 2 <= raw[4] <= 32:
        return []
    seen = {describe(r, r["base"], names)}
    options = []
    for i in range(raw[4]):
        if i == r["base"]:
            continue
        label = describe(r, i, names)
        if label not in seen:
            seen.add(label)
            options.append(i)
    return options


def choose(net, row, names):
    """The chooser has only the acting view at the second decision."""
    r = public(row)
    options = menu(r, names)
    if not options:
        return None
    scores = forecast(net, r["actor"], [(r, i) for i in options])
    obs = fingerprint(r)
    order = rank(scores, [obs] * len(options))
    return dict(
        observation=obs,
        turn=r["turn"],
        ask=r["ask"],
        base=r["base"],
        actor=r["actor"],
        teacher=describe(r, r["base"], names),
        options=options,
        names=[describe(r, i, names) for i in options],
        scores=scores,
        picks={k: options[v[0]] for k, v in order.items()},
    )


def verify(row, obs, seat, move):
    check(
        row["actor"] == seat
        and fingerprint(row) == obs["observation"]
        and all(row[k] == obs[k] for k in ("ask", "turn", "base"))
        and move != row["base"]
        and 0 <= move < bytes.fromhex(row["x"])[4],
        "different menu",
    )


def rollout(h, g, c, selector, locked=None, key="distance"):
    """Always discover the next menu after the intervention, never transpose a recorded later move."""
    row = h.ask("start", g["seed"], 2)
    index = 0
    second = None
    while "x" in row:
        if index >= 1800:
            row = {"error": "prompt cap"}
            break
        pick = row["base"]
        if index == c["index"]:
            verify(row, c, c["seat"], c["move"])
            pick = c["move"]
        elif (
            index > c["index"]
            and second is None
            and row["actor"] == c["seat"]
            and row["turn"] <= c["turn"] + 2
        ):
            if locked is not None:
                if index == locked["index"]:
                    second = locked
            else:
                proposal = selector(public(row))
                if proposal is not None:
                    second = dict(proposal, index=index)
            if second is not None:
                pick = second["picks"][key]
                verify(row, second, c["seat"], pick)
        row = h.ask("play" if index else "finish", pick)
        index += 1
    check(
        index > c["index"] and ("winner" in row or "error" in row), "unfinished replay"
    )
    check(locked is None or second == locked, "missed second move")
    return second, row


def cpu():
    stats = resource.getrusage(resource.RUSAGE_CHILDREN)
    return time.process_time() + stats.ru_utime + stats.ru_stime


def probe(net, g, c, names):
    def run(locked=None, key="distance"):
        h = Host(g["file"], g["pair"], "115", MODE)
        try:
            return rollout(h, g, c, lambda r: choose(net, r, names), locked, key)
        finally:
            h.close()

    before = cpu()
    second, end = run()
    if second is None:
        return dict(
            second=None, ends={k: end for k in ARMS}, plays=1, cpu=cpu() - before
        )
    cached = {second["picks"]["distance"]: end}
    for k, move in second["picks"].items():
        if move not in cached:
            cached[move] = run(second, k)[1]
    return dict(
        second=second,
        ends={k: cached[second["picks"][k]] for k in ARMS},
        plays=len(cached),
        cpu=cpu() - before,
    )


def schedule(records):
    # Top root from each rule, retaining overlap. Equal coverage for all 25 deals.
    groups = {}
    for row in records:
        chosen = [k for k in ARMS if row["ranks"][k] == 1]
        if chosen:
            groups.setdefault(row["deal"], []).append(
                (row["trial"], chosen, row["source"])
            )
    check(
        len(groups) == 25
        and all(
            sorted(k for _, keys, _ in rows for k in keys) == sorted(ARMS)
            for rows in groups.values()
        ),
        "bad coverage",
    )
    return [
        (i, *group[j])
        for j in range(len(ARMS))
        for i, group in sorted(groups.items())
        if j < len(group)
    ]


def summarize(records):
    def count(rows, k):
        outcomes = Counter(r["results"][k] for r in rows)
        return dict(
            games=len(rows),
            outcomes=dict(outcomes),
            rescued_deals=len({r["deal"] for r in rows if r["results"][k] == "rescue"}),
        )

    return dict(
        roots=len(records),
        plays=sum(r["plays"] for r in records),
        cpu=sum(r["cpu"] for r in records),
        followup=sum(r["second"] is not None for r in records),
        disagree=sum(
            r["second"] is not None and len(set(r["second"]["picks"].values())) > 1
            for r in records
        ),
        by_second={k: count(records, k) for k in ARMS},
        both={k: count([r for r in records if k in r["first"]], k) for k in ARMS},
    )


def run(a):
    panel = settings("development")
    check(panel == load(a / "dev/settings.json"), "development only")
    f = a / "distance/result.json"
    r = load(f)
    check(
        r["ranking"] == digest(a / "distance/ranking.json")
        and digest(weights(a)) == load(a / "distance/settings.json")["checkpoint"],
        "wrong ranks",
    )
    jobs = schedule(r["rows"])
    out = a / "compound"
    manifest(
        out,
        dict(
            input=digest(f),
            weights=digest(weights(a)),
            actor=digest("actor"),
            program=digest(__file__),
            distance=digest(Path(__file__).with_name("jepa_distance.py")),
            roots=len(jobs),
            rule="Top intervention per method per reach deal. First distinct follow-up within two turns on original actor. Reuse identical choices. Hold both seats at v115 elsewhere.",
        ),
    )
    names = ["unknown"] + load(Path("names.json"))
    net = CardPlayer(None, weights(a)).net
    records = []
    for i, j, keys, sha in jobs:
        g = panel["games"][i]
        src = a / "reach" / f"{i:03}-{j:02}.json.gz"
        original = read(src)
        check(digest(src) == sha and original["game"] == g, "stale intervention")
        c = original["action"]
        dest = out / src.name
        if not dest.exists():
            record = probe(net, g, c, names)
            save(dest, dict(**record, source=sha))
        d = read(dest)
        check(d["source"] == sha, "wrong source")
        if d["second"] is None:
            check(
                all(
                    d["ends"][k].get(q) == original["end"].get(q)
                    for k in ARMS
                    for q in ("winner", "turn", "error", "life")
                ),
                "changed unmodified line",
            )
        outcomes = {
            k: classify(c["seat"], original["end"], end) for k, end in d["ends"].items()
        }
        records.append(
            dict(
                deal=i,
                trial=j,
                seat=c["seat"],
                first=keys,
                move=c,
                results=outcomes,
                baseline=original["end"],
                sha=digest(dest),
                **d,
            )
        )
        print(
            len(records),
            i,
            j,
            d["plays"],
            (d["second"] or {}).get("ask"),
            outcomes,
            round(d["cpu"], 2),
            flush=True,
        )
    summary = summarize(records)
    (out / "result.tmp").write_text(
        json.dumps(dict(summary=summary, rows=records), indent=2) + "\n"
    )
    (out / "result.tmp").replace(out / "result.json")
    print(json.dumps(summary))


if __name__ == "__main__":
    torch.set_num_threads(1)
    run(Path(sys.argv[1]))
