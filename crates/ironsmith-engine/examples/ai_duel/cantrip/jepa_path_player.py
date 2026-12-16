"""Paired, receding-horizon play from successive states of a single sampled path."""

from collections import Counter
from pathlib import Path
import json
import random
import numpy as np

from jepa_advantage import describe
from jepa_dual import DualRater
from jepa_path_value import inputs, control, score
from jepa_turn import tempo_options, choose
from jepa_views import Views
from jepa_worlds import fingerprint, UNSAMPLEABLE

BUDGET = 64
MARGIN = 0.032
FLOOR = -0.01
DEPTH = 5
POLICIES = ("static-5", "two-3")


def encode(encoder, reply, turn, seat, n, *, limit=DEPTH):
    """Drop observations once scored. Never read outcomes of a live game."""
    layers = reply["boundaries"]
    h = len(layers)
    if (
        not 1 <= h <= limit
        or any(len(layer) != n for layer in layers)
        or (h == limit) != (reply["stopped"] is None)
    ):
        raise ValueError("incomplete matched forecasts")
    states = [v for row in layers for v in row]
    raw, idx, ends = DualRater.inputs(states, seat)
    values = np.zeros((h * n, 3))
    done = np.zeros(h * n, dtype=bool)
    for i, s in enumerate(states):
        boundary = turn + i // n
        if i in ends:
            if not turn <= s["turn"] <= boundary or (
                i >= n and done[i - n] and s != states[i - n]
            ):
                raise ValueError("invalid terminal ordering")
            values[i] = ends[i]
            done[i] = True
        elif s["turn"] != boundary + 1:
            raise ValueError("misaligned future")
    if raw:
        logits = encoder.encode(raw, np.full(len(idx), seat))
        v = 1 / (1 + np.exp(-logits.astype(float).clip(-60, 60)))
        values[idx] = np.stack(
            [
                0.65 * v[:, :4].mean(1) + 0.35 * v[:, 4:7].mean(1),
                0.65 * v[:, 7:11].mean(1) + 0.35 * v[:, 11:14].mean(1),
                v[:, 14:].mean(1),
            ],
            1,
        )
    x = values.reshape(h, n, 3).transpose(1, 0, 2)
    return dict(
        x=x.tolist(), end=done.reshape(h, n).T.tolist(), stopped=reply["stopped"]
    )


def forecast(trace, n, policy, weights):
    """On a capped path, compare both players at the deepest common fallback."""
    if policy not in POLICIES:
        raise ValueError("unknown path policy")
    x = np.asarray(trace["x"], dtype=float)[None]
    t = np.asarray(trace["end"])[None]
    if (
        x.ndim != 4
        or x.shape[1] != n
        or not 1 <= x.shape[2] <= DEPTH
        or (x.shape[2] == DEPTH) != (trace["stopped"] is None)
    ):
        raise ValueError("unexpected path length")
    h = x.shape[2]
    inputs(x, t, h)
    if h == DEPTH and policy == "static-5":
        return score(x, t, weights)[0]
    return control(x, t, min(h, 3), "two")[0]


def sample_rng(obs):
    return random.Random("turn-v1:" + obs)


def pick(trials, choices):
    valid = [np.asarray(t["values"]) for t in trials if "values" in t]
    if len(valid) == 2:
        return choices[choose(valid, MARGIN, FLOOR)]
    if len(valid) > 2:
        raise ValueError("too many successful samples")
    if (
        len(valid) == 1
        and max(valid[0]) - valid[0][0] < MARGIN / 2
        or len(trials) == 4
        or trials
        and trials[-1].get("error") in UNSAMPLEABLE | {"long priority window"}
    ):
        return choices[0]
    return None


class Search:
    def __init__(self, root, weights):
        self.encoder = Views(root)
        self.names = ["unknown"] + json.loads(Path("names.json").read_text())
        self.weights = weights

    def player(self, seat, policy, cache):
        return Pilot(self, seat, policy, cache)


class Pilot:
    def __init__(self, search, seat, policy, cache):
        self.search, self.seat, self.policy, self.cache = search, seat, policy, cache
        self.probes = []
        self.cost = Counter()
        self.seen = set()
        self.changed = []
        self.skipped = -1

    def done(self):
        return len(self.probes) >= BUDGET

    def sample(self, host, salt, choices, turn):
        result = host.ask("paths", salt, choices, DEPTH, {})
        if "error" in result:
            return dict(error=result["error"])
        return encode(self.search.encoder, result, turn, self.seat, len(choices))

    rate = staticmethod(forecast)

    @staticmethod
    def options(row):
        return tempo_options(row, True)

    def decide(self, h, row, prev, index):
        if row["actor"] != self.seat or "truth" in row or row.get("node", 0) != 0:
            raise ValueError("invalid observation")
        base = row["base"]
        if self.done() or row["turn"] == self.skipped:
            return base
        moves = self.options(row)
        if not moves:
            return base
        choices = [base, *moves]
        if len(set(choices)) != len(choices):
            raise ValueError("duplicate candidate")
        names = [describe(row, i, self.search.names) for i in choices]
        tag = (row["turn"], row["ask"], tuple(sorted(names)))
        if tag in self.seen:
            return base
        self.seen.add(tag)
        obs = fingerprint(row)
        rng = sample_rng(obs)
        trials = []
        p = dict(
            index=index,
            turn=row["turn"],
            ask=row["ask"],
            observation=obs,
            choices=choices,
            names=names,
            trials=trials,
            chosen=base,
        )
        self.probes.append(p)
        while (answer := pick(trials, choices)) is None:
            salt = rng.getrandbits(56)
            # The driver gives the two players an empty shared cache for
            # just this deal and seat. Never reuse after even one differing move.
            key = (tuple(self.changed), index, obs, salt, tuple(choices))
            if key in self.cache:
                h.pause()
                self.cost["hits"] += 1
                trace = self.cache[key]
            else:
                trace = self.sample(h, salt, choices, row["turn"])
                self.cache[key] = trace
            if "error" in trace:
                err = trace["error"]
                trials.append(dict(salt=salt, error=err))
                self.cost[err] += 1
                if err == "long priority window":
                    self.skipped = row["turn"]
            else:
                values = self.rate(trace, len(choices), self.policy, self.search.weights)
                trials.append(dict(salt=salt, trace=trace, values=values.tolist()))
                self.cost["paired"] += 1
                if trace["stopped"]:
                    self.cost["truncated"] += 1
        p["chosen"] = answer
        if answer != base:
            self.changed.append((index, answer))
            self.cost["overrides"] += 1
        return answer


def verify(data, policy, weights, *, rate=forecast, max_choices=7):
    """Rebuild all moves from the logged values, including early stopping."""
    if len(data["probes"]) > BUDGET:
        raise ValueError("search budget exceeded")
    counts = Counter()
    for p in data["probes"]:
        rng = sample_rng(p["observation"])
        choices = p["choices"]
        if (
            len(set(choices)) != len(choices)
            or not 2 <= len(choices) <= max_choices
            or len(p["names"]) != len(choices)
            or not 1 <= len(p["trials"]) <= 4
        ):
            raise ValueError("invalid menu or trial count")
        trials = []
        for t in p["trials"]:
            if pick(trials, choices) is not None or t["salt"] != rng.getrandbits(56):
                raise ValueError("unexpected sample")
            if "error" in t:
                if set(t) != {"salt", "error"}:
                    raise ValueError("ambiguous failure")
                counts[t["error"]] += 1
            else:
                values = rate(t["trace"], len(choices), policy, weights)
                if not np.allclose(t["values"], values, rtol=0, atol=1e-10):
                    raise ValueError("damaged forecast")
                counts["paired"] += 1
                if t["trace"]["stopped"]:
                    counts["truncated"] += 1
            trials.append(t)
        if pick(trials, choices) != p["chosen"]:
            raise ValueError("unjustified action")
        if p["chosen"] != choices[0]:
            counts["overrides"] += 1
    costs = Counter(data["cost"])
    if costs.pop("hits", 0) < 0 or costs != counts:
        raise ValueError("wrong attempt counts")
    return counts
