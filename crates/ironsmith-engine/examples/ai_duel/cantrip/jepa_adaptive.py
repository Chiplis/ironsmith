"""Extend unfinished v115 pairs from sampled turn boundaries, with a hard cap."""

from copy import deepcopy
from jepa_world_play import RULES, accept
from jepa_worlds import compare, finish_pair, measure
from jepa_source_history import adjacent

HORIZONS = (RULES["horizon"], 12, 24)


def unresolved(attempts):
    s = measure(attempts)
    return bool(
        s["censored"]
        and not (s["failed"] or s["harm"] or accept(s))
        and s["complete"] + s["censored"] >= 2
        and s["net"] + s["censored"] >= 1
    )


def snapshot(attempts, root_turn, horizon):
    # Node handles are ephemeral, local to one actor between two seeks.
    saved = deepcopy(attempts)
    for a in saved:
        for e in a.get("ends", []):
            if e.get("censored"):
                if e.pop("node", 0) <= 0 or e["turn"] != root_turn + horizon + 1:
                    raise ValueError("bad rollout checkpoint")
            elif "node" in e or "x" in e or "truth" in e:
                raise ValueError("unexpected continuation")
    return dict(horizon=horizon, attempts=saved)


def simulate(host, root, choice):
    attempts = compare(
        host,
        root,
        choice,
        count=RULES["count"],
        horizon=HORIZONS[0],
        stream=RULES["stream"],
        checkpoint=True,
    )
    stages = [snapshot(attempts, root["turn"], HORIZONS[0])]
    for lo, hi in zip(HORIZONS, HORIZONS[1:]):
        if not unresolved(attempts):
            break
        for a in attempts:
            if "ends" not in a or "gain" in a:
                continue
            for side, e in enumerate(a["ends"]):
                if e.get("censored"):
                    a["ends"][side] = host.ask("resume", e["node"], hi - lo)
            finish_pair(a, root["actor"])
        stages.append(snapshot(attempts, root["turn"], hi))
    return stages


class AdaptivePlayer:
    """One seat on a live research host. Call decide only at that seat's prompts."""

    def __init__(self, policy, seat):
        if seat not in (0, 1):
            raise ValueError("invalid seat")
        self.policy = policy
        self.seat = seat
        self.new_game()

    def new_game(self):
        self.override = None
        self.probes = []

    def decide(self, host, row, prev=None):
        """prev is the immediately preceding prompt, omitted across seats."""
        if row["actor"] != self.seat or "truth" in row or row.get("node", 0) != 0:
            raise ValueError("expected live acting seat")
        if (
            self.override is not None
            or len(self.probes) >= RULES["max_probes"]
            or (self.probes and self.probes[-1]["move"]["turn"] == row["turn"])
        ):
            return row["base"]
        move = self.policy.propose(row, adjacent(row, prev))
        if move is None:
            return row["base"]
        stages = simulate(host, row, move["choice"])
        self.probes.append(dict(move=move, stages=stages))
        if accept(measure(stages[-1]["attempts"])):
            self.override = move
            return move["choice"]
        return row["base"]
