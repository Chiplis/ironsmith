"""A second opinion on two common v115 choices, with a separate history and budget."""

from collections import Counter
import numpy as np

from jepa_advantage import describe
from jepa_distance import public
from jepa_features import unpack, PASS
from jepa_frontier import check
from jepa_hand_player import Memory
from jepa_order_player import decision
from jepa_path_player import forecast, sample_rng
from jepa_spare import available, POLICY
from jepa_worlds import fingerprint

BUDGET = {"land": 2, "activate": 4}
WIDTH = 3
START = 5


def select(tokens, actions, names, base, turn):
    """Preserve distinct activation slots, group interchangeable land names."""
    check(
        len(tokens) == len(actions) == len(names) and 0 <= base < len(tokens),
        "invalid menu",
    )
    if tokens[base] == PASS and turn >= START:
        return (
            "activate",
            [k for k, c in enumerate(actions) if k != base and c == 3][:WIDTH],
        )
    if actions[base] == 1:
        seen = {names[base]}
        moves = []
        for k, c in enumerate(actions):
            if c == 1 and names[k] not in seen:
                moves.append(k)
                seen.add(names[k])
        return "land", moves[:WIDTH]
    return None, []


def candidates(row):
    public(row)
    if row["ask"] != "Priority":
        return None, []
    raw = bytes.fromhex(row["x"])
    start, count = raw[3:5]
    if count < 2 or count > 32 or raw[5]:
        return None, []
    mask = int.from_bytes(raw[6 : 6 + (count + 7) // 8], "little")
    check(
        raw[0] == 4 and start + count == raw[2] and mask == 2**count - 1,
        "incomplete menu",
    )
    d = unpack([raw])
    check(row["actor"] == d["nums"][0, 1:3, 18].argmax(), "wrong perspective")
    cats = d["cats"][0, start : start + count]
    ptr = d["ptrs"][0, start : start + count, 0]
    names = [int(d["card"][0, i]) if i != 255 else 0 for i in ptr]
    return select(cats[:, 7], cats[:, 8], names, row["base"], row["turn"])


def prove(p, weights):
    """Rebuild both the stopping point and the chosen move from paired forecasts."""
    trials = []
    rng = sample_rng(p["observation"])
    moves = p["choices"]
    check(
        2 <= len(moves) <= WIDTH + 1 and len(set(moves)) == len(moves),
        "invalid choices",
    )
    for t in p["trials"]:
        check(
            decision("symmetric", trials, moves) is None
            and t["salt"] == rng.getrandbits(56),
            "altered sequence",
        )
        if "error" in t:
            check(
                set(t) == {"salt", "error"} and isinstance(t["error"], str),
                "ambiguous error",
            )
        else:
            scores = forecast(t["trace"], len(moves), POLICY, weights)
            check(
                set(t) == {"trace", "values", "salt"}
                and np.array_equal(scores, t["values"]),
                "altered trace",
            )
        trials.append(t)
    answer = decision("symmetric", trials, moves)
    check(answer is not None and answer == p["chosen"], "incorrect recommendation")


class Review:
    def __init__(self, main, prior, weights):
        self.main, self.prior, self.weights = main, prior, weights
        self.memory = Memory(main.seat)
        self.probes, self.cost = main.probes, main.cost
        self.extra, self.spent, self.seen = [], Counter(), set()

    def done(self):
        return self.main.done()

    def decide(self, host, row, prev, index):
        self.memory.observe(row)
        ready = available(self.main, row)
        selected = self.main.decide(host, row, prev, index)
        if not ready or selected != row["base"] or not available(self.main, row):
            return selected
        role, alts = candidates(row)
        key = (row["turn"], role)
        if not alts or key in self.seen or self.spent[role] >= BUDGET[role]:
            return selected
        self.seen.add(key)
        self.spent[role] += 1
        prior = self.prior.predict(self.memory, row)
        moves = [selected, *alts]
        obs = fingerprint(row)
        p = dict(
            index=index,
            observation=obs,
            turn=row["turn"],
            ask=row["ask"],
            role=role,
            choices=moves,
            names=[describe(row, k, self.main.policy.names) for k in moves],
            prior=prior,
            trials=[],
        )
        rng = sample_rng(obs)
        self.extra.append(p)
        while (answer := decision("symmetric", p["trials"], moves)) is None:
            salt = rng.getrandbits(56)
            trace = host.sample(row, moves, salt, prior["weights"])
            if "error" in trace:
                t = dict(salt=salt, error=trace["error"])
                self.spent["unavailable"] += 1
            else:
                scores = forecast(trace, len(moves), POLICY, self.weights)
                t = dict(salt=salt, trace=trace, values=scores.tolist())
                self.spent["paired"] += 1
                self.spent["truncated"] += int(bool(trace["stopped"]))
            p["trials"].append(t)
        p["chosen"] = answer
        if answer != selected:
            self.spent[role + "_changes"] += 1
        return answer

    def audit(self):
        for p in self.extra:
            prove(p, self.weights)
        check(
            len(self.extra) == len(self.seen)
            and all(
                sum(p["role"] == k for p in self.extra) == self.spent[k] <= n
                for k, n in BUDGET.items()
            ),
            "review budget exceeded",
        )
