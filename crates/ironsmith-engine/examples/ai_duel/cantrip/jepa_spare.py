"""Five-turn estimates for legal alternatives the resource player did not consider."""

from collections import Counter

from jepa_advantage import describe
from jepa_breadth import options, MAX_WIDTH
from jepa_hand_player import Memory
from jepa_path_player import forecast, pick, sample_rng, verify
from jepa_windows import LIMIT
from jepa_worlds import fingerprint

POLICY = "static-5"
ARMS = ("history", "uniform")


def available(main, row):
    return (
        not main.done()
        and main.pending is None
        and not main.formation
        and not main.beam
        and main.intent is None
        and row["turn"] >= main.policy.cfg["first"]
        and row["turn"] > main.follow_through
        and row["turn"] != main.exhausted_turn
    )


def omitted(row, probes):
    """Exclude both the usual shortlist and anything actually searched here."""
    head = bytes.fromhex(row["x"][:12])
    if head[5] or head[4] < 2:
        return None, []
    primary, role, _, broad = options(row)
    covered = {row["base"], *primary}
    for p in probes:
        covered.update(p["choices"])
    return role or row["ask"], [k for k in broad if k not in covered]


class Spare:
    def __init__(self, main, prior, weights):
        self.main, self.prior, self.weights = main, prior, weights
        self.memory = Memory(main.seat)
        self.probes, self.cost = main.probes, main.cost
        self.extra, self.spent, self.seen = [], Counter(), set()

    def done(self):
        return self.main.done()

    def decide(self, host, row, prev, index):
        self.memory.observe(row)
        main = self.main
        eligible = len(self.extra) < LIMIT and available(main, row)
        start = len(main.probes)
        move = main.decide(host, row, prev, index)
        if not eligible or move != row["base"] or not available(main, row):
            return move
        role, moves = omitted(row, main.probes[start:])
        tag = row["turn"], role
        if not moves or tag in self.seen:
            return move
        self.seen.add(tag)
        choices = [move, *moves]
        obs = fingerprint(row)
        prior = (
            self.prior.predict(self.memory, row)
            if self.prior is not None
            else dict(mode="uniform", weights={}, frames=[])
        )
        p = dict(
            index=index,
            observation=obs,
            turn=row["turn"],
            ask=row["ask"],
            role=role,
            choices=choices,
            names=[describe(row, k, main.policy.names) for k in choices],
            prior=prior,
            trials=[],
        )
        self.extra.append(p)
        rng = sample_rng(obs)
        while (answer := pick(p["trials"], choices)) is None:
            salt = rng.getrandbits(56)
            trace = host.sample(row, choices, salt, prior["weights"])
            if "error" in trace:
                err = trace["error"]
                self.spent[err] += 1
                trial = dict(salt=salt, error=err)
            else:
                values = forecast(trace, len(choices), POLICY, self.weights)
                self.spent["paired"] += 1
                if trace["stopped"]:
                    self.spent["truncated"] += 1
                trial = dict(salt=salt, trace=trace, values=values.tolist())
            p["trials"].append(trial)
        if answer != move:
            self.spent["overrides"] += 1
        p["chosen"] = answer
        return answer

    def audit(self):
        if len(self.extra) > LIMIT:
            raise ValueError("additional search budget exceeded")
        verify(
            dict(probes=self.extra, cost=self.spent),
            POLICY,
            self.weights,
            max_choices=MAX_WIDTH + 1,
        )
