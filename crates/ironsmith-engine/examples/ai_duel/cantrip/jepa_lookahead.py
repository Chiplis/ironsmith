"""Compare the two most probable actions at selected low-confidence prompts.

The alternative to full PUCT below limits native branch steps per seat.
Every comparison uses the same hypothetical deal for both continuations.
"""

from collections import Counter
import random
import numpy as np
from jepa_branches import continuation
from jepa_features import unpack, CAST
from search import search


def candidates(row, prob):
    if row["turn"] < 2 or prob.max() > 0.96:
        return None
    if row["ask"] == "Priority":
        d = unpack([bytes.fromhex(row["x"])])
        actions = d["cats"][0, d["legal"][0], 8]
        if actions[prob.argmax()] == 1 or CAST not in actions:
            return None
    if row["ask"] not in (
        "Priority",
        "ChooseTarget",
        "DeclareAttackers",
        "DeclareBlockers",
        "ChooseCards",
        "May",
    ):
        return None
    return np.argsort(-prob, kind="stable")[:2].tolist()


def compare(host, net, row, pred, options, rng, stats, limit):
    if not options or limit < 2:
        return None
    world = host.ask("world", rng.getrandbits(56), pred[2])
    if "error" in world:
        stats["rejected"] += 1
        return None
    seat = row["actor"]
    if world["node"] == 0 or world["actor"] != seat or world["x"] != row["x"]:
        raise ValueError("different observation")
    end = []
    depth = min(12, limit // 2)
    for i in options:
        nxt = continuation(host, world, int(i), seat, row["turn"], depth)
        # Charge the full allocation for a censored line.
        stats["steps"] += nxt["ply"] if nxt else depth
        if not nxt:
            stats["censored"] += 1
            return None
        end.append(nxt)
    if all("x" in e for e in end):
        if end[0]["x"] == end[1]["x"] or end[0]["turn"] != end[1]["turn"]:
            stats["unmatched"] += 1
            return None
    values = (
        iter(net([e for e in end if "x" in e]))
        if any("x" in e for e in end)
        else iter(())
    )

    def value(e):
        if "winner" in e:
            if e["winner"] is None:
                return 0.0
            return 1.0 if e["winner"] == seat else -1.0
        return next(values)[0]

    score = [value(e) for e in end]
    stats["compared"] += 1
    margin = np.log(max(pred[1][options[0]], 1e-10) / max(pred[1][options[1]], 1e-10))
    if score[1] - score[0] > 0.08 + 0.05 * margin:
        stats["overrides"] += 1
        return options[1]
    return options[0]


def play(host, nets, seed, budget, *, puct_seat=None):
    """Run either bilateral lookahead or the original PUCT on just one seat."""
    row = host.ask("start", seed, 2)
    stats = [Counter(), Counter()]
    salt = 559000 if puct_seat is None else 124741
    rngs = [random.Random(salt + i) for i in range(2)]
    live = False
    for step in range(1800):
        if "error" in row or "winner" in row:
            break
        seat = row["actor"]
        st = stats[seat]
        st["prompts"] += 1
        st[row["ask"]] += 1
        net = nets[seat]
        pred = net([row])[0]
        choice = int(pred[1].argmax())
        if puct_seat is not None:
            if (
                seat == puct_seat
                and st["attempts"] < budget
                and row["turn"] >= 2
                and pred[1][choice] < 0.96
            ):
                st["attempts"] += 1
                found = search(host, net, rngs[seat], row, pred, st)
                if found:
                    visits, _ = found
                    move = max(
                        range(len(visits)), key=lambda i: (visits[i], pred[1][i])
                    )
                    st["roots"] += 1
                    st["overrides"] += int(choice != move)
                    choice = move
        elif not live and st["attempts"] < 6 and st["steps"] < budget - 1:
            opts = candidates(row, pred[1])
            if opts:
                st["attempts"] += 1
                result = compare(
                    host, net, row, pred, opts, rngs[seat], st, budget - st["steps"]
                )
                if result is not None:
                    choice = result
        st["changed"] += int(choice != row["base"])
        if puct_seat is not None:
            switch = not live and stats[puct_seat]["attempts"] >= budget
        else:
            switch = not live and (
                row["turn"] >= 9
                or all(s["attempts"] >= 6 or s["steps"] >= budget - 1 for s in stats)
            )
        child = host.ask("finish" if switch else "play", choice)
        if not (live or switch) and "error" in child and choice != row["base"]:
            child = host.ask("play", row["base"])
            st["fallback"] += 1
        live |= switch
        row = child
    if "winner" not in row and "error" not in row:
        row = {"error": "prompt cap"}
    return dict(
        seed=seed,
        seat=2,
        winner=row.get("winner"),
        error=row.get("error"),
        end=row,
        stats=[dict(s) for s in stats],
        streamed=live,
    )
