"""Search full combat declarations, committing only to a shared visible sequence."""

from jepa_advantage import describe
from jepa_worlds import UNSAMPLEABLE, fingerprint


def declaration(steps, root, seat):
    if not steps or len(steps) > 64:
        raise ValueError("missing or oversized combat plan")
    keys = []
    for step in steps:
        row = step["row"]
        if (
            "truth" in row
            or row["actor"] != seat
            or row["turn"] != root["turn"]
            or row["ask"] != root["ask"]
            or row["ask"] not in ("DeclareAttackers", "DeclareBlockers")
        ):
            raise ValueError("combat plan left its declaration")
        raw = bytes.fromhex(row["x"])
        base, pick = row["base"], step["pick"]
        if raw[0] != 4 or raw[5] or min(base, pick) < 0 or max(base, pick) >= raw[4]:
            raise ValueError("invalid combat option")
        keys.append((fingerprint(row), base, pick))
    if keys[0][0] != root["observation"] or keys[0][1] != root["choices"][0]:
        raise ValueError("combat plan changed root")
    return tuple(keys)


def evaluate(host, probe, policy, seat, rng, prior, cost):
    from jepa_turn import choose

    trials = []
    plans = {}
    # The actor simulates each complete declaration in a single engine
    # step. Only the teacher and common legal plans can enter the vote.
    for _ in range(4):
        salt = rng.getrandbits(56)
        arms = host.ask("formation", salt, probe["horizon"], prior)
        if isinstance(arms, dict):
            reason = arms["error"]
            cost[reason] += 1
            probe["trials"].append(dict(salt=salt, error=reason))
            if reason in UNSAMPLEABLE or reason == "long priority window":
                break
            continue
        if not arms:
            raise ValueError("no teacher declaration")
        values = policy.rater.values([arm["state"] for arm in arms], seat)
        if len(values) != len(arms):
            raise ValueError("lost declaration")
        scores = {}
        for arm, v in zip(arms, values):
            key = declaration(arm["steps"], probe, seat)
            if not scores and any(base != pick for _, base, pick in key):
                raise ValueError("missing teacher declaration")
            if key in scores and scores[key] != float(v):
                raise ValueError("ambiguous combat replay")
            plans[key] = arm["steps"]
            scores[key] = float(v)
        teacher = next(iter(scores))
        cost["paired"] += 1
        cost["formations"] += len(scores)
        trials.append((salt, scores))
        probe.setdefault("declarations", []).append(
            dict(
                salt=salt,
                actions=[[p for _, _, p in k] for k in scores],
                values=list(scores.values()),
            )
        )
        if len(trials) == 1:
            if max(scores.values()) - scores[teacher] < policy.cfg["margin"] / 2:
                break
            continue
        if teacher != next(iter(trials[0][1])):
            return []
        common = [key for key in scores if key in trials[0][1]]
        if len(common) < 2:
            return []
        best = choose([[s[k] for k in common] for _, s in trials], policy.cfg["margin"])
        if not best:
            return []
        key = common[best]
        result = []
        for i, ((obs, base, pick), step) in enumerate(zip(key, plans[key])):
            menu = [base, pick] if base != pick else [base]
            evidence = [
                dict(salt=seed, values=[s[teacher], s[key]][: len(menu)])
                for seed, s in trials
            ]
            result.append(
                dict(
                    index=probe["index"] + i,
                    turn=probe["turn"],
                    ask=probe["ask"],
                    observation=obs,
                    choices=menu,
                    chosen=pick,
                    horizon=probe["horizon"],
                    names=[describe(step["row"], c, policy.names) for c in menu],
                    trials=evidence,
                    formation_start=probe["index"],
                )
            )
        return result
    return []
