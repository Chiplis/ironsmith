"""Compare previously omitted activations and pre-land spells on private simulations."""

import random
import numpy as np

from jepa_advantage import describe
from jepa_dual import DualRater
from jepa_features import unpack, CAST, PASS
from jepa_race import RaceRater
from jepa_turn import Mixed, choose, tempo_options
from jepa_worlds import fingerprint, UNSAMPLEABLE

MARGIN = 0.032
LIMIT = 12
WIDTH = 3


def candidates(row, flexible=True):
    """Find new options only. No card names, deal IDs or outcome labels."""
    if row.get("node", 0) != 0 or set(row).intersection(
        ("truth", "winner", "seed", "sampled_opponent", "end")
    ):
        raise ValueError("requires a visible decision")
    if row["ask"] != "Priority":
        return None, []
    raw = bytes.fromhex(row["x"])
    start, count = raw[3:5]
    b = row["base"]
    if raw[0] != 4 or raw[5] or not 0 <= b < count:
        raise ValueError("invalid priority choice")
    d = unpack([raw])
    if row["actor"] != d["nums"][0, 1:3, 18].argmax():
        raise ValueError("wrong perspective")
    c = d["cats"][0, start : start + count]
    role = "pass" if c[b, 7] == PASS else {1: "land", CAST: "cast"}.get(int(c[b, 8]))
    if not role:
        return None, []
    old = set(tempo_options(row, flexible))
    # The native category for a non-mana activation is 3. Preserve separate
    # permanents and abilities, even if their printed names are identical.
    allowed = (3, CAST) if role == "land" else (3,)
    choices = [
        i
        for kind in allowed
        for i in range(count)
        if c[i, 8] == kind and i != b and i not in old
    ]
    return role, choices[:WIDTH]


class Raters:
    def __init__(self, root, control):
        self.guide = Mixed(control, RaceRater(root / "race.pt"))
        self.dual = DualRater(root / "dual.pt")

    def score(self, states, seat, role):
        if len({s["turn"] for s in states if "winner" not in s}) > 1:
            raise ValueError("unaligned boundaries")
        guide = self.guide.values(states, seat)
        if role == "pass":
            return dict(values=guide.tolist(), guide=guide.tolist())
        joint = self.dual.values(states, seat)
        return dict(
            values=((guide + joint) / 2).tolist(),
            guide=guide.tolist(),
            joint=joint.tolist(),
        )


def salts(observation):
    rng = random.Random("omitted-v1:" + observation)
    return [rng.getrandbits(56) for _ in range(4)]


def eligible(pilot, row):
    return (
        row["ask"] == "Priority"
        and not pilot.done()
        and pilot.pending is None
        and not pilot.formation
        and row["turn"] >= pilot.policy.cfg["first"]
        and row["turn"] > pilot.follow_through
        and row["turn"] != pilot.exhausted_turn
    )


class Windows:
    """Leave the original search budget and its accepted moves intact."""

    def __init__(self, pilot, raters):
        self.main = pilot
        self.raters = raters
        self.cost = pilot.cost
        self.extra = {}
        self.seen = set()

    def done(self):
        return self.main.done()

    @property
    def probes(self):
        by_index = {p["index"]: p for p in self.main.probes}
        if len(by_index) != len(self.main.probes):
            raise ValueError("duplicate primary decision")
        for index, p in self.extra.items():
            prior = by_index.get(index)
            if prior:
                if (
                    prior["chosen"] != p["choices"][0]
                    or prior["observation"] != p["observation"]
                    or set(prior["choices"][1:]).intersection(p["choices"][1:])
                ):
                    raise ValueError("primary decision already covered")
                p = dict(p, primary=prior)
            by_index[index] = p
        return [by_index[i] for i in sorted(by_index)]

    def decide(self, host, row, prev, index):
        pilot = self.main
        before = len(self.extra) < LIMIT and eligible(pilot, row)
        selected = pilot.decide(host, row, prev, index)
        if not before or selected != row["base"] or not eligible(pilot, row):
            return selected
        role, moves = candidates(row)
        key = (row["turn"], role)
        if not moves or key in self.seen:
            return selected
        self.seen.add(key)
        choices = [selected, *moves]
        obs = fingerprint(row)
        p = dict(
            index=index,
            turn=row["turn"],
            ask="Priority",
            extra_window=role,
            choices=choices,
            chosen=selected,
            observation=obs,
            horizon=0,
            names=[describe(row, i, pilot.policy.names) for i in choices],
            trials=[],
        )
        self.extra[index] = p
        self.cost["additional_windows"] += 1
        scores = []
        for salt in salts(obs):
            command = "conditioned" if role == "pass" else "opposed"
            states = host.ask(command, salt, choices, 0, {})
            if isinstance(states, dict):
                err = states["error"]
                p["trials"].append(dict(salt=salt, error=err))
                self.cost["window_error"] += 1
                if err in UNSAMPLEABLE or err == "long priority window":
                    break
                continue
            if len(states) != len(choices):
                raise ValueError("incomplete paired forecast")
            result = self.raters.score(states, pilot.seat, role)
            p["trials"].append(dict(salt=salt, **result))
            scores.append(result["values"])
            self.cost["window_pairs"] += 1
            if len(scores) == 2:
                k = choose(scores, MARGIN)
                p["chosen"] = choices[k]
                self.cost["window_changes"] += int(k > 0)
                self.cost["overrides"] += int(k > 0)
                break
        return p["chosen"]


def verify(probe, row=None):
    """Recompute the comparison and optionally check the original menu in replay."""
    tag, choices = probe["extra_window"], probe["choices"]
    seq = probe["trials"]
    if (
        tag not in ("land", "cast", "pass")
        or probe["ask"] != "Priority"
        or probe["horizon"] != 0
        or not 2 <= len(choices) <= WIDTH + 1
        or len(set(choices)) != len(choices)
        or not 1 <= len(seq) <= 4
        or [p["salt"] for p in seq] != salts(probe["observation"])[: len(seq)]
    ):
        raise ValueError("invalid window evidence")
    if row is not None:
        role, moves = candidates(row)
        if (
            fingerprint(row) != probe["observation"]
            or row["turn"] != probe["turn"]
            or tag != role
            or choices != [row["base"], *moves]
        ):
            raise ValueError("window differs from native options")
    if "primary" in probe:
        p = probe["primary"]
        if (
            any(p[key] != probe[key] for key in ("turn", "ask", "index", "observation"))
            or p["chosen"] != p["choices"][0]
            or p["chosen"] != choices[0]
            or set(p["choices"][1:]).intersection(choices[1:])
        ):
            raise ValueError("window replaced an accepted choice")
    scores = []
    for t in seq:
        if len(scores) >= 2:
            raise ValueError("extra evidence after decision")
        if "error" in t:
            if set(t) != {"salt", "error"}:
                raise ValueError("failed sample used for scoring")
            continue
        cols = ("guide", "values") if tag == "pass" else ("guide", "joint", "values")
        a = np.asarray([t[k] for k in cols], dtype=float)
        if (
            a.shape != (len(cols), len(choices))
            or not np.isfinite(a).all()
            or a.min() < 0
            or a.max() > 1
            or not np.allclose(a[-1], a[:-1].mean(0), rtol=0, atol=1e-12)
        ):
            raise ValueError("wrong window scores")
        scores.append(a[-1])
    selected = choose(scores, MARGIN) if len(scores) == 2 else 0
    if choices[selected] != probe["chosen"]:
        raise ValueError("unsupported window change")
