"""Search full visible move sequences, then check them on independent hands."""

from collections import deque
import numpy as np
from jepa_advantage import describe
from jepa_worlds import fingerprint


def signature(row):
    return [fingerprint(row), row["ask"], row["base"]]


def path_info(result, seat, turn):
    rows = result["trace"]
    if len(rows) > 8 or any(
        r["actor"] != seat or r["turn"] != turn or "truth" in r for r in rows
    ):
        raise ValueError("invalid observations in a sampled sequence")
    return [signature(r) for r in rows]


def children(path, rows):
    """Try alternate plays even beyond intervening mandatory choices."""
    from jepa_turn import tempo_options

    prefix = list(path)
    count = 0
    for r in rows[len(path) - 1 :]:
        moves = tempo_options(r, True)
        for j in moves[:2]:
            yield tuple([*prefix, j])
            count += 1
            if count >= 3:
                return
        prefix.append(r["base"])


def search(pilot, host, p, rng):
    """Grow a beam in one sample. Recheck every finalist on two new samples."""
    seat = pilot.seat
    base = p["choices"][0]
    baseline = (base,)
    depth = 1 if p["turn"] >= 5 else 2
    policy = pilot.policy
    cost = pilot.cost
    salt = rng.getrandbits(56)
    p.update(beam_search=dict(salt=salt, rounds=[]), horizon=depth)
    scores = {}
    traces = {}
    stamps = {}

    def evaluate(seed, paths):
        arms = host.ask("beam", seed, [list(q) for q in paths], depth, {})
        if isinstance(arms, dict):
            error = arms["error"]
            cost[error] += 1
            if error == "long priority window":
                pilot.exhausted_turn = p["turn"]
            return {}
        if len(arms) != len(paths):
            raise ValueError("missing beam")
        valid = [(q, a) for q, a in zip(paths, arms) if "state" in a]
        if not valid:
            return {}
        v = policy.rater.values([a["state"] for _, a in valid], seat)
        if len(v) != len(valid) or not np.isfinite(v).all():
            raise ValueError("invalid sequence scores")
        cost["beam_paths"] += len(arms)
        return {
            q: (float(value), a["trace"], path_info(a, seat, p["turn"]))
            for (q, a), value in zip(valid, v)
        }

    frontier = [(m,) for m in p["choices"]]
    for level in range(3):
        if not frontier:
            break
        batch = evaluate(salt, frontier)
        if not batch or (not level and baseline not in batch):
            break
        p["beam_search"]["rounds"].append([[list(q), v[0]] for q, v in batch.items()])
        for q, (score, rows, stamp) in batch.items():
            if len(stamp) < len(q) - 1:
                raise ValueError("truncated sequence")
            scores[q], traces[q], stamps[q] = score, rows, stamp
        if level == 2:
            break
        # Keep two routes alive, with a preference for distinct first moves.
        selected = []
        for q in sorted(batch, key=lambda q: -scores[q]):
            if any(r[0] == q[0] for r in selected):
                continue
            if any(children(q, traces[q])):
                selected.append(q)
            if len(selected) == 2:
                break
        frontier = list(
            dict.fromkeys(
                r for q in selected for r in children(q, traces[q]) if r not in scores
            )
        )

    if baseline not in scores:
        return base
    finalists = [
        q
        for q in sorted(scores, key=lambda q: (-scores[q], len(q)))
        if scores[q] >= scores[baseline] + 0.02
    ][:3]
    if not finalists:
        return base
    valid = {q: [] for q in finalists}
    for _ in range(4):
        seed = rng.getrandbits(56)
        batch = evaluate(seed, [baseline, *valid])
        if baseline not in batch:
            if pilot.exhausted_turn == p["turn"]:
                break
            continue
        cost["paired"] += 1
        for q in list(valid):
            if q not in batch or batch[q][2][: len(q) - 1] != stamps[q][: len(q) - 1]:
                del valid[q]
                continue
            trial = dict(
                salt=seed,
                values=[batch[baseline][0], batch[q][0]],
                trace=batch[q][2][: len(q) - 1],
            )
            valid[q].append(trial)
        if not valid:
            return base
        if len(next(iter(valid.values()))) == 2:
            break

    def gain(q):
        d = [t["values"][1] - t["values"][0] for t in valid[q]]
        return np.mean(d) if len(d) == 2 and min(d) >= -0.01 else -np.inf

    winner = max(valid, key=gain)
    if gain(winner) < policy.cfg["margin"]:
        return base
    # Match all intervening observations, including decisions left to v115.
    steps = []
    for r, j in zip(traces[winner], winner[1:]):
        steps.append([*signature(r), j])
    samples = valid[winner]
    p["beam"] = dict(
        path=list(winner), steps=steps, samples=samples, margin=policy.cfg["margin"]
    )
    p["chosen"] = winner[0]
    p["names"] = [p["names"][0], p["names"][p["choices"].index(winner[0])]]
    p["choices"] = [base, winner[0]]
    p["trials"] = samples
    if winner[0] == base:
        p["choices"] = p["choices"][:1]
        p["names"] = p["names"][:1]
        p["trials"] = [dict(salt=t["salt"], values=t["values"][:1]) for t in samples]
    cost["overrides"] += int(winner[0] != base)
    cost["accepted_lines"] += 1
    pilot.beam.extend((p, i) for i in range(len(steps)))
    return p["chosen"]


def follow(pilot, row, index):
    p, i = pilot.beam.popleft()
    step = p["beam"]["steps"][i]
    if row["turn"] != p["turn"] or signature(row) != step[:3]:
        pilot.beam.clear()
        pilot.cost["abandoned_lines"] += 1
        return None
    pick = step[3]
    if not 0 <= pick < bytes.fromhex(row["x"])[4]:
        raise ValueError("move outside visible menu")
    base = row["base"]
    if base != pick:
        pilot.probes.append(
            dict(
                index=index,
                turn=row["turn"],
                ask=row["ask"],
                observation=step[0],
                choices=[base, pick],
                chosen=pick,
                names=[describe(row, j, pilot.policy.names) for j in (base, pick)],
                horizon=p["horizon"],
                trials=p["beam"]["samples"],
                beam_from=p["index"],
                step=i,
            )
        )
        pilot.cost["beam_followed"] += 1
        pilot.cost["overrides"] += 1
    return pick
