"""Paired successive elimination over legal alternatives to the teacher."""

import numpy as np
from jepa_worlds import UNSAMPLEABLE


def rank(rows):
    x = np.asarray(rows, dtype=float)
    if (
        x.ndim != 2
        or x.shape[0] < 2
        or x.shape[1] < 2
        or not np.isfinite(x).all()
        or ((x < 0) | (x > 1)).any()
    ):
        raise ValueError("incomplete paired round")
    delta = x[:, 1:] - x[:, :1]
    avg = delta.mean(axis=0)
    se = delta.std(axis=0, ddof=1) / np.sqrt(len(x))
    # Earlier rounds may retain an uncertain move. Finalists have to win
    # after accounting for sampling noise on the paired differences.
    order = 1 + np.argsort(-(avg - 0.35 * se), kind="stable")
    return order.tolist(), delta, avg, se


def approve(rows, margin):
    _, d, avg, se = rank(rows)
    if d.shape[1] != 1 or len(d) < 4:
        return False
    # A single sampled opponent mistake cannot justify a deviation.
    return bool(
        avg[0] >= max(margin, 0.85 * se[0])
        and d.sum() > d.max() + 0.01
        and (d > 0.005).sum() >= 2
    )


def play(pilot, host, probe, rng):
    all_moves = probe["choices"]
    base = all_moves[0]
    origins = list(range(len(all_moves)))
    active = origins
    trials = probe["trials"]
    depth = 3 if probe["turn"] < 7 else 4
    probe.update(horizon=depth, rounds=[])
    margin = pilot.policy.cfg["margin"]
    good = []
    for target, keep in [(2, 2), (4, 1), (6, 0)]:
        moves = [all_moves[i] for i in active]
        section = dict(choices=moves, trials=[])
        probe["rounds"].append(section)
        while len(good) < target and len(trials) < target + 2:
            salt = rng.getrandbits(56)
            states = host.ask("conditioned", salt, moves, depth, {})
            if isinstance(states, dict):
                err = states["error"]
                pilot.cost[err] += 1
                section["trials"].append(dict(salt=salt, error=err))
                trials.append(dict(salt=salt, error=err))
                if err == "long priority window":
                    pilot.exhausted_turn = probe["turn"]
                if err in UNSAMPLEABLE or err == "long priority window":
                    return base
                continue
            if len(states) != len(moves):
                raise ValueError("lost an active branch")
            values = pilot.policy.rater.values(states, pilot.seat).tolist()
            trial = dict(
                salt=salt, values=values, terminal=["winner" in s for s in states]
            )
            section["trials"].append(trial)
            trials.append(trial)
            good.append(dict(zip(active, values)))
            pilot.cost["paired"] += 1
        if len(good) < target:
            return base
        x = [[s[j] for j in active] for s in good]
        order, delta, avg, se = rank(x)
        best = order[0]
        j = best - 1
        if target == 2:
            # Retain contenders after a split vote. The first world alone
            # is never used to dismiss a legal move.
            order = [
                i for i in order if delta[:, i - 1].max() > 0.008 and avg[i - 1] > -0.04
            ]
            if not order:
                return base
        elif target == 4 and (avg[j] < 0.012 or delta[:, j].max() <= 0.015):
            return base
        if not keep or (target == 4 and delta[:, j].min() > 0.015 and avg[j] > margin):
            finalist = active[best]
            rows = [[s[0], s[finalist]] for s in good]
            if not approve(rows, margin):
                return base
            probe["pool"] = dict(choices=all_moves, names=probe["names"])
            probe["choices"] = [base, all_moves[finalist]]
            probe["names"] = [probe["names"][0], probe["names"][finalist]]
            probe["trials"] = [
                dict(salt=r["salt"], values=[s[0], s[finalist]])
                for r, s in zip((t for t in trials if "values" in t), good, strict=True)
            ]
            probe["chosen"] = all_moves[finalist]
            probe["margin"] = margin
            pilot.cost["overrides"] += 1
            return probe["chosen"]
        active = [0] + [active[i] for i in order[:keep]]
    return base


def verify(probe):
    original = probe.get("pool", probe)
    base = original["choices"][0]
    selected = probe["chosen"]
    prev = set(original["choices"])
    salts = set()
    rows = []
    for j, stage in enumerate(probe["rounds"]):
        moves = stage["choices"]
        if (
            j > 2
            or moves[0] != base
            or len(set(moves)) != len(moves)
            or not set(moves) <= prev
            or selected not in moves
            or (j == 0 and moves != original["choices"])
            or (j and len(moves) > 4 - j)
        ):
            raise ValueError("invalid active moves")
        prev = set(moves)
        for t in stage["trials"]:
            if t["salt"] in salts:
                raise ValueError("duplicate sampled hand")
            salts.add(t["salt"])
            if "values" in t:
                if len(t["values"]) != len(moves):
                    raise ValueError("mismatched tournament arms")
                rows.append(
                    dict(
                        salt=t["salt"],
                        values=[t["values"][0], t["values"][moves.index(selected)]],
                    )
                )
    if selected != base and (
        rows != probe["trials"]
        or not approve([t["values"] for t in rows], probe["margin"])
    ):
        raise ValueError("invalid tournament evidence")
