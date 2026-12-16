"""Compare using mana now with reserving it for combat or the other player."""

import random
import numpy as np

from jepa_features import CAST, PASS, STACK, unpack
from jepa_worlds import fingerprint, UNSAMPLEABLE
from jepa_advantage import describe


def action(row):
    """A voluntary cast on an empty stack in one of our own main phases."""
    if "truth" in row:
        raise ValueError("hidden labels")
    if row["ask"] != "Priority":
        return None
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c, n, k = d["cats"][0], d["nums"][0], d["kind"][0]
    start, count = raw[3:5]
    if (
        c[0, 3] not in (4, 10)
        or c[start + row["base"], 8] != CAST
        or not n[1:3, 18] @ n[1:3, 19]
        or ((k == 3) & (c[:, 0] == STACK)).any()
    ):
        return None
    for i in range(count):
        if c[start + i, 7] == PASS:
            return i, d
    return None


def has_answer(data, texts):
    c, n = data["cats"][0], data["nums"][0]
    hand = (data["kind"][0] == 3) & (c[:, 0] == 2) & (c[:, 1] == 1)
    mana = (
        (data["kind"][0] == 3) & (c[:, 0] == 6) & (c[:, 2] == 1) & (n[:, 8] > 0)
    ).sum()
    for i in np.flatnonzero(hand):
        text = texts[data["card"][0, i]]
        if ("type: instant" in text or "flash" in text.splitlines()) and (
            8 * n[i, 3] <= mana or "rather than pay" in text
        ):
            return True
    return False


def timing(row, policy, defer=None):
    """Save selected cards in hand for combat or a response on the stack."""
    if "truth" in row:
        raise ValueError("hidden labels")
    if row["ask"] != "Priority":
        return None
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c, n, k = d["cats"][0], d["nums"][0], d["kind"][0]
    start, count = raw[3:5]
    if (
        c[0, 3] in (6, 7)
        or c[start + row["base"], 8] != CAST
        or not n[1:3, 18] @ n[1:3, 19]
        or ((k == 3) & (c[:, 0] == STACK)).any()
    ):
        return None
    cards = d["card"][0]
    if defer is None:
        hand = (k == 3) & (c[:, 0] == 2) & (c[:, 1] == 1)

        def reactive(text):
            return "type: instant" in text and any(
                t in text
                for t in (
                    "until end of turn",
                    "hexproof",
                    "indestructible",
                    "counter target",
                    "target creature",
                    "target permanent",
                    "any target",
                    "target spell",
                )
            )

        defer = sorted(
            {policy.names[j] for j in cards[hand] if j and reactive(policy.texts[j])}
        )
    if not 1 <= len(defer) <= 32:
        return None

    def source(i):
        j = d["ptrs"][0, start + i, 0]
        return policy.names[cards[j]] if j != 255 and cards[j] else None

    if source(row["base"]) not in defer:
        return None
    for i in range(count):
        if c[start + i, 8] == 1:
            return i, defer
    for i in range(count):
        if c[start + i, 8] == CAST and source(i) and source(i) not in defer:
            return i, defer
    for i in range(count):
        if c[start + i, 7] == PASS:
            return i, defer
    return None


def check_steps(steps, row, policy=None, defer=None):
    keys = []
    for step in steps:
        other = step["row"]
        choice = action(other) if defer is None else timing(other, policy, defer)
        if (
            choice is None
            or choice[0] != step["pick"]
            or other["actor"] != row["actor"]
            or other["turn"] != row["turn"]
        ):
            raise ValueError("invalid reserve continuation")
        keys.append([fingerprint(other), other["base"], step["pick"]])
    return keys


def explore(pilot, host, row, index, alternative, defer=None):
    """Only replace a teacher cast when both draws support the same plan."""
    base = row["base"]
    policy = pilot.policy
    probe = dict(
        index=index,
        turn=row["turn"],
        ask="Priority",
        observation=fingerprint(row),
        choices=[base, alternative],
        chosen=base,
        names=[describe(row, j, policy.names) for j in (base, alternative)],
        horizon=2,
        trials=[],
    )
    extra = []
    if defer:
        probe["defer"] = defer
        extra = [defer]
    rng = random.Random("reserve-v1:" + probe["observation"])
    scores, scripts = [], []
    margin = max(policy.cfg["margin"], 0.045)
    for _ in range(4):
        salt = rng.getrandbits(56)
        result = host.ask(
            "reserve", salt, probe["choices"], probe["horizon"], {}, *extra
        )
        if "error" in result:
            probe["trials"].append(dict(salt=salt, error=result["error"]))
            if (
                result["error"] in UNSAMPLEABLE
                or result["error"] == "long priority window"
            ):
                break
            continue
        pair = policy.rater.values(result["states"], pilot.seat)
        if len(pair) != 2 or not np.isfinite(pair).all():
            raise ValueError("invalid reserve comparison")
        try:
            steps = check_steps(result["steps"], row, policy, defer)
        except ValueError:
            if not defer:
                raise
            # A generated or face-down source may not have a vocabulary id.
            # Only follow plans we can reconstruct from the player's view.
            probe["trials"].append(dict(salt=salt, error="unrecognized timing step"))
            break
        probe["trials"].append(dict(salt=salt, values=pair.tolist(), steps=steps))
        pilot.cost["paired"] += 1
        scores.append(float(pair[1] - pair[0]))
        scripts.append(steps)
        if scores[-1] < 0.005:
            break
        if len(scores) == 2:
            if np.mean(scores) >= margin and scripts[0] == scripts[1]:
                probe.update(chosen=alternative, plan=scripts[0])
            break
    return probe


class Reserve:
    def __init__(self):
        self.origin = None
        self.next = 0
        self.tested = set()

    def follow(self, pilot, row, index):
        """Return None outside the plan, including on a changed main phase."""
        origin = self.origin
        if origin is None:
            return None
        if row["turn"] != origin["turn"]:
            self.origin = None
            return None
        if "defer" in origin and self.next >= len(origin["plan"]):
            self.origin = None
            return None
        move = (
            timing(row, pilot.policy, origin["defer"])
            if "defer" in origin
            else action(row)
        )
        if move is None:
            return row["base"]
        key = [fingerprint(row), row["base"], move[0]]
        if self.next >= len(origin["plan"]) or key != origin["plan"][self.next]:
            self.origin = None
            pilot.cost["reserve_discarded"] += 1
            return None
        # These scores belong to the whole timing decision, not to a new
        # choice made in isolation at this later window.
        record = dict(
            index=index,
            ask="Priority",
            turn=row["turn"],
            observation=key[0],
            choices=key[1:],
            chosen=key[2],
            horizon=origin["horizon"],
            names=[describe(row, j, pilot.policy.names) for j in key[1:]],
            planned_by=origin["index"],
            step=self.next,
            trials=origin["trials"],
        )
        pilot.probes.append(record)
        self.next += 1
        pilot.cost["overrides"] += 1
        pilot.cost["reserve_followed"] += 1
        return key[2]

    def consider(self, pilot, host, row, index):
        if len(self.tested) >= 6 or row["turn"] in self.tested:
            return row["base"]
        defer = None
        if pilot.policy.cfg["profile"] == "timing":
            candidate = timing(row, pilot.policy)
            if candidate is None:
                return row["base"]
            defer = candidate[1]
        else:
            candidate = action(row)
            if candidate is None or not has_answer(candidate[1], pilot.policy.texts):
                return row["base"]
        self.tested.add(row["turn"])
        proposal = explore(pilot, host, row, index, candidate[0], defer)
        pilot.cost["reserve_trials"] += 1
        current = (
            pilot.probes[-1]
            if pilot.probes and pilot.probes[-1]["index"] == index
            else None
        )
        if "plan" in proposal:
            if current is not None:
                proposal["initial"] = pilot.probes.pop()
            self.origin = proposal
            self.next = 0
            pilot.cost["overrides"] += 1
            pilot.cost["reserved"] += 1
            pilot.probes.append(proposal)
        elif current is None:
            pilot.probes.append(proposal)
        else:
            current["reserve"] = proposal
        return proposal["chosen"]
