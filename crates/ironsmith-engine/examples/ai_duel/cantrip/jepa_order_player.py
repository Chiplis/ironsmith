"""Apply the five-turn history experiment to simultaneous legal alternatives."""

from collections import Counter
import numpy as np
from jepa_advantage import describe
from jepa_breadth import options, MAX_WIDTH
from jepa_frontier import check
from jepa_hand_player import Memory, WeightedHost
from jepa_path_player import BUDGET, MARGIN, FLOOR, sample_rng, encode, forecast, pick
from jepa_resample import JointPath, FIVE
from jepa_turn import choose
from jepa_worlds import UNSAMPLEABLE, fingerprint

ARMS = ("symmetric", "original")
HEADER = ("index", "turn", "ask", "choices", "observation", "names", "hand_history")


def decision(arm, trials, moves):
    """Both arms finish with exactly the same choice rule on two valid draws."""
    check(
        arm in ARMS
        and 2 <= len(moves) <= MAX_WIDTH + 1
        and len(set(moves)) == len(moves)
        and len(trials) <= 4,
        "invalid menu or policy",
    )
    good = [np.asarray(t["values"], float) for t in trials if "values" in t]
    check(
        len(good) <= 2
        and all(
            v.shape == (len(moves),)
            and np.isfinite(v).all()
            and v.max() <= 1
            and v.min() >= 0
            for v in good
        ),
        "invalid scores",
    )
    if arm == "original":
        return pick(trials, moves)
    if len(good) == 2:
        return moves[choose(good, MARGIN, FLOOR)]
    # A move that misses the floor cannot qualify with any second sample.
    if good and (good[0][1:] - good[0][0]).max() < FLOOR:
        return moves[0]
    if len(trials) == 4 or (
        trials and trials[-1].get("error") in UNSAMPLEABLE | {"long priority window"}
    ):
        return moves[0]
    return None


def request(host, encoder, seat, probe, salt):
    sim = WeightedHost(host, probe["hand_history"]["weights"])
    path = JointPath(sim, True)
    moves = probe["choices"]
    head = path.ask("path_begin", salt, moves, 9, {})
    if "error" in head:
        return {"error": head["error"]}
    raw = path.fixed()
    trace = encode(encoder, raw, probe["turn"], seat, len(moves))
    trace["work"] = raw["work"]
    return {"trace": trace}


def rate(trial, n, weights):
    if "error" in trial:
        check(
            set(trial) == {"salt", "error"} and isinstance(trial["error"], str),
            "ambiguous failure",
        )
        return trial
    trace = trial["trace"]
    w = np.array(trace["work"])
    check(
        w.shape == (n,)
        and np.issubdtype(w.dtype, np.integer)
        and w.min() >= 0
        and (w.max() <= 160 or trace["stopped"] == "rollout work limit")
        and trace["stopped"] != "paused",
        "wrong work counts",
    )
    scores = forecast(trace, n, FIVE, weights).tolist()
    return dict(salt=trial["salt"], trace=trace, values=scores)


def prefix(arm, p, weights):
    """Rerate the visible simulation traces up to the requested stopping time."""
    seq = []
    rng = sample_rng(p["observation"])
    for trial in p["trials"]:
        if decision(arm, seq, p["choices"]) is not None:
            break
        check(trial["salt"] == rng.getrandbits(56), "unexpected draw")
        actual = rate(trial, len(p["choices"]), weights)
        check(actual == trial, "changed score")
        seq.append(actual)
    answer = decision(arm, seq, p["choices"])
    check(answer is not None, "missing requested sample")
    return dict(p, trials=seq, chosen=answer)


def cost(probes):
    c = Counter()
    for p in probes:
        v = [t for t in p["trials"] if "values" in t]
        c["probes"] += 1
        c["attempts"] += len(p["trials"])
        c["draws"] += len(v)
        c["unavailable"] += int(not v)
        c["paired"] += int(len(v) == 2)
        c["changes"] += int(p["chosen"] != p["choices"][0])
        c["model"] += int(p["hand_history"]["mode"] == "model")
        c["work"] += sum(sum(t["trace"]["work"]) for t in v)
        c["capped"] += sum(t["trace"]["stopped"] is not None for t in v)
    return dict(c)


class Player:
    """The cache is a read-only record of simulated draws on the same action prefix."""

    def __init__(self, seat, arm, search, prior, record=None, replay=False):
        self.seat, self.arm, self.search, self.prior = seat, arm, search, prior
        self.record, self.replay = record, replay
        self.probes = []
        self.cost = {}
        self.seen = set()
        self.skip = -1
        self.history = Memory(seat)

    def done(self):
        return len(self.probes) >= BUDGET

    def decide(self, host, row, prev, index):
        check(
            row["actor"] == self.seat and not row.get("node", 0) and "truth" not in row,
            "hidden input",
        )
        self.history.observe(row)
        base = row["base"]
        if self.done() or row["turn"] == self.skip:
            return base
        other = options(row)[3]
        if not other:
            return base
        moves = [base, *other]
        names = [describe(row, i, self.search.names) for i in moves]
        tag = (row["turn"], row["ask"], tuple(sorted(names)))
        if tag in self.seen:
            return base
        self.seen.add(tag)
        obs = fingerprint(row)
        p = dict(
            index=index,
            turn=row["turn"],
            ask=row["ask"],
            choices=moves,
            names=names,
            observation=obs,
            hand_history=self.prior.predict(self.history, row),
        )
        check(p["hand_history"]["frames"][-1] == obs, "wrong prior")
        if self.record is not None:
            k = len(self.probes)
            check(k < len(self.record), "extra probe")
            cached = self.record[k]
            check(
                all(p[key] == cached[key] for key in HEADER),
                "different prefix or hand model",
            )
            p = prefix(self.arm, cached, self.search.weights)
            if self.replay:
                check(p == cached, "damaged cached decision")
            else:
                # Match the live branch checkpoint even when using stored samples.
                host.pause()
            if p["chosen"] != cached["chosen"]:
                self.record = None
        else:
            check(not self.replay, "forecast requested during replay")
            rng = sample_rng(obs)
            trials = []
            while (answer := decision(self.arm, trials, moves)) is None:
                salt = rng.getrandbits(56)
                t = request(host, self.search.encoder, self.seat, p, salt)
                trials.append(
                    rate(dict(salt=salt, **t), len(moves), self.search.weights)
                )
            p.update(trials=trials, chosen=answer)
        if p["trials"][-1].get("error") == "long priority window":
            self.skip = p["turn"]
        self.probes.append(p)
        return p["chosen"]


def projection(game, weights):
    """The original rule only ever needs a prefix. Return None at first changed move."""
    probes = []
    for p in game["probes"]:
        alt = prefix("original", p, weights)
        if p["chosen"] != alt["chosen"]:
            return None
        # The checkpoint failure is deterministic for this priority window.
        check(
            (p["trials"][-1].get("error") == "long priority window")
            == (alt["trials"][-1].get("error") == "long priority window"),
            "different turn skip",
        )
        probes.append(alt)
    return dict(game, probes=probes, cost=cost(probes))
