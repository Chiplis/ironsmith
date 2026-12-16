"""Find a same-turn win over the complete priority menu and its immediate follow-ups."""

import random
from jepa_turn import tempo_options
from jepa_features import unpack
from jepa_worlds import fingerprint
from jepa_distance import public
from jepa_frontier import check

LIFE = 6
WIDTH = 8
MAX_MOVES = 12
ATTEMPTS = 4
SAMPLES = 2


def menu(row):
    r = public(row)
    if r["ask"] != "Priority":
        return []
    raw = bytes.fromhex(r["x"])
    d = unpack([raw])
    n = d["nums"][0, 1:3]
    check(int(n[:, 18].argmax()) == r["actor"], "wrong seat")
    if (
        not n[:, 18] @ n[:, 19]
        or d["cats"][0, 0, 3] not in (4, 5, 6, 7)
        or min(n[:, 0]) * 16 > LIFE
    ):
        return []
    shortlist = tempo_options(r, True)
    if not shortlist:
        return []
    # Equal card names can still refer to different permanents. Retain the legal slot.
    return list(dict.fromkeys([r["base"], *shortlist, *range(raw[4])]))[:MAX_MOVES]


def lines(arms, choices, seat, turn):
    """Keep terminal wins only. A plan is identified by its precise future visible menu."""
    check(len(arms) == len(choices), "missing move")
    wins = []
    for j, arm in zip(choices, arms, strict=True):
        picks = arm["picks"]
        states = arm["states"]
        check(
            len(states) == len(picks) + 1 and len(set(picks)) == len(picks),
            "missing candidate",
        )
        if any("truth" in state or "sampled_opponent" in state for state in states):
            raise ValueError("hidden information")
        for state in states:
            if "winner" in state:
                check(state["turn"] == turn, "wrong terminal")
            else:
                check(
                    state["actor"] == seat and state["turn"] == turn + 1,
                    "wrong boundary",
                )
        if states[0].get("winner") == seat:
            if j == choices[0]:
                return []
            wins.append((j, None))
        if not picks:
            continue
        next_row = public(arm["next"])
        check(
            next_row["actor"] == seat and next_row["turn"] == turn,
            "unexpected follow-up",
        )
        for move, state in zip(picks, states[1:], strict=True):
            check(
                0 <= move < bytes.fromhex(next_row["x"])[4]
                and move != next_row["base"],
                "illegal second move",
            )
            if state.get("winner") == seat:
                wins.append(
                    (
                        j,
                        (
                            fingerprint(next_row),
                            next_row["ask"],
                            next_row["base"],
                            move,
                        ),
                    )
                )
    return wins


def propose(host, row):
    r = public(row)
    choices = menu(r)
    if not choices:
        return None
    observation = fingerprint(r)
    rng = random.Random("finish-v1:" + observation)
    trials = []
    surviving = None
    usable = 0
    for _ in range(ATTEMPTS):
        salt = rng.getrandbits(56)
        result = host.ask("lines", salt, choices, 0, {}, WIDTH, True)
        if isinstance(result, dict):
            trials.append(dict(salt=salt, error=result["error"]))
            continue
        wins = lines(result, choices, r["actor"], r["turn"])
        trials.append(dict(salt=salt, wins=wins))
        surviving = wins if surviving is None else [p for p in surviving if p in wins]
        usable += 1
        if not surviving or usable == SAMPLES:
            break
    pick = None
    if surviving and usable == SAMPLES:
        j, second = min(
            surviving, key=lambda p: (p[1] is not None, choices.index(p[0]))
        )
        pick = dict(first=j, second=second)
    return dict(
        observation=observation,
        actor=r["actor"],
        turn=r["turn"],
        choices=choices,
        trials=trials,
        pick=pick,
    )


def follow(proposal, row):
    r = public(row)
    plan = proposal["pick"]
    if not plan or not plan["second"]:
        return None
    obs, ask, base, other = plan["second"]
    if (
        r["actor"] != proposal["actor"]
        or r["turn"] != proposal["turn"]
        or fingerprint(r) != obs
        or r["ask"] != ask
        or r["base"] != base
    ):
        return None
    check(0 <= other < bytes.fromhex(r["x"])[4] and other != base, "illegal follow-up")
    return other
