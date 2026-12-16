"""Combine two searches with identical random streams and different beliefs."""

from collections import defaultdict
from math import isfinite, fsum

from jepa_frontier import check
from jepa_path_player import FLOOR, MARGIN, sample_rng
from jepa_resample import FIVE


def ballots(record):
    """Align *successful* observations by salt even if only one search rejected a draw."""
    info = record["arms"][FIVE]
    rng = sample_rng(record["observation"])
    check(
        1 <= info["attempts"] <= 4 and len(record["samples"]) >= info["attempts"],
        "bad attempts",
    )
    keys = []
    work = 0
    for event in record["samples"][: info["attempts"]]:
        check(event["salt"] == rng.getrandbits(56), "different sample stream")
        if "error" in event:
            check("traces" not in event, "error with score")
            continue
        trace = event["traces"][FIVE]
        keys.append(event["salt"])
        work += sum(trace["work"][0])
    values = info["gaps"]
    check(
        len(keys) == len(values) == len(set(keys)) <= 2
        and all(isfinite(v) and -1 <= v <= 1 for v in values),
        "missing or invalid advantage",
    )
    ok = len(keys) == 2 and min(values) >= FLOOR and sum(values) / 2 >= MARGIN
    check((info["status"] == "change") == ok, "inconsistent vote")
    return dict(zip(keys, values)), work


def resolve(a, b):
    """The two samplers share salts. Never count both paths as independent votes."""
    check(
        a["choices"] == b["choices"]
        and a["observation"] == b["observation"]
        and len(set(a["choices"])) == 2,
        "different decision",
    )
    u, wu = ballots(a)
    h, wh = ballots(b)
    merged = defaultdict(list)
    for r in [u, h]:
        for salt, gap in r.items():
            merged[salt].append(gap)
    votes = {k: fsum(v) / len(v) for k, v in merged.items()}
    y, z = [r["arms"][FIVE]["status"] == "change" for r in (a, b)]
    # At least one search must confirm its candidate with a second successful draw.
    safe = (
        (y or z)
        and len(votes) >= 2
        and min(votes.values()) >= FLOOR
        and fsum(votes.values()) / len(votes) >= MARGIN
    )
    return dict(
        accept=dict(uniform=y, history=z, either=y or z, both=y and z, pooled=safe),
        uniform=u,
        history=h,
        paired=votes,
        uniform_work=wu,
        history_work=wh,
    )


def select(a, b):
    return a["choices"][int(resolve(a, b)["accept"]["pooled"])]


def five(host, encoder, row, alt, plan):
    """Run only the fixed search. Each prior can stop at its own first weak draw."""
    from jepa_worlds import fingerprint
    from jepa_path_player import pick
    from jepa_resample import assess, draw

    check(
        set(row).isdisjoint({"truth", "end", "winner", "seed", "sampled_opponent"})
        and row.get("node", 0) == 0,
        "not a visible decision",
    )
    obs = fingerprint(row)
    rng = sample_rng(obs)
    choices = [row["base"], alt]
    trials = []
    events = []
    gaps = []
    while (action := pick(trials, choices)) is None:
        salt = rng.getrandbits(56)
        raw = draw(
            host, encoder, row["actor"], row["turn"], choices, salt, plan, [FIVE]
        )
        if "error" in raw:
            reject = dict(salt=salt, error=raw["error"])
            events.append(reject)
            trials.append(reject)
            continue
        t = raw["traces"][FIVE]
        values = assess(FIVE, t, plan).tolist()
        trials.append(dict(salt=salt, values=values))
        gaps.append(values[1] - values[0])
        events.append(dict(salt=salt, traces={FIVE: t}))
    return dict(
        observation=obs,
        choices=choices,
        samples=events,
        arms={
            FIVE: dict(
                attempts=len(events),
                gaps=gaps,
                status="change" if action == alt else "retain",
            )
        },
    )


def search(host, encoder, row, alt, plan, prior, memory):
    """Apply the live decision rule on one legal alternative without advancing the game."""
    from jepa_hand_player import WeightedHost
    from jepa_breadth import options

    check(
        memory.seat == row["actor"] and alt != row["base"] and alt in options(row)[3],
        "wrong visible alternative",
    )
    estimate = prior.predict(memory, row)
    u = five(host, encoder, row, alt, plan)
    h = (
        five(WeightedHost(host, estimate["weights"]), encoder, row, alt, plan)
        if estimate["weights"]
        else u
    )
    return select(u, h), dict(uniform=u, history=h, prior=estimate)
