"""Evaluate turn policies on paired hidden draws, conditioning on later menus."""

from functools import lru_cache
import json
from pathlib import Path
import random
import re

import numpy as np

from jepa_advantage import describe
from jepa_features import BATTLE, CAST, PASS, STACK, unpack
from jepa_worlds import fingerprint, UNSAMPLEABLE


@lru_cache(maxsize=1)
def cards():
    texts = json.loads(Path("texts.json").read_text())
    return [""] + [
        texts.get(n, "").lower() for n in json.loads(Path("names.json").read_text())
    ]


@lru_cache(maxsize=4096)
def role(text):
    if "type: instant" in text:
        if re.search(r"counter target .*?spell", text):
            return "counter"
        if ("target creature" in text or "target permanent" in text) and (
            "until end of turn" in text or "this turn" in text
        ):
            if re.search(r"\+[1-9]\d*/\+\d+", text):
                return "pump"
            if any(
                k in text
                for k in (
                    "hexproof",
                    "protection from",
                    "indestructible",
                    "when this creature dies",
                    "undying",
                )
            ):
                return "protect"
        if re.search(r"deals? \d damage to any target", text):
            return "burn"
        if re.search(
            r"(destroy|exile|return) target (?:non\w+ )?(creature|permanent)|target creature gets -\d",
            text,
        ):
            return "remove"
    if re.search(r"type: [^\n]*creature", text):
        return "body"
    if "draw a card" in text and re.search(r"type: (?:instant|sorcery)", text):
        return "dig"
    return ""


def damage(text):
    m = re.search(r"deals? (\d+) damage to any target", text)
    return int(m[1]) if m else 0


def policy(row):
    """A contingent line. Each call receives only the current acting view."""
    if set(row).intersection(("truth", "end", "winner", "seed", "sampled_opponent")):
        raise ValueError("privileged input")
    if row["ask"] not in ("Priority", "ChooseTarget", "DeclareAttackers"):
        return None
    raw = bytes.fromhex(row["x"])
    start, k = raw[3:5]
    b = row["base"]
    if not 0 <= b < k or raw[0] != 4 or raw[5]:
        raise ValueError("invalid menu")
    d = {key: v[0] for key, v in unpack([raw]).items()}
    c, n, ptr = d["cats"], d["nums"], d["ptrs"]
    if n[1:3, 18].argmax() != row["actor"]:
        raise ValueError("wrong perspective")
    text = cards()

    def name(j):
        return text[d["card"][j]] if j != 255 else ""

    def ref(i):
        return int(ptr[start + i, 0])

    def mv(j):
        return round(8 * n[j, 3]) if j != 255 else 0

    def power(j):
        return round(8 * n[j, 0]) if j != 255 else 0

    def health(j):
        return round(8 * (n[j, 1] - n[j, 69]))

    def infect(j):
        return "infect" in name(j) and "damage" in name(j)

    own = bool(n[1:3, 18] @ n[1:3, 19])
    phase = int(c[0, 3])
    objects = d["kind"] == 3
    field = objects & (c[:, 0] == BATTLE) & (n[:, 5] > 0)
    ours = list(np.flatnonzero(field & (c[:, 2] == 1)))
    enemy = list(np.flatnonzero(field & (c[:, 2] == 2)))
    stack = np.flatnonzero(objects & (c[:, 0] == STACK))
    opposed = any(c[j, 2] == 2 for j in stack)
    ready = [j for j in ours if not n[j, 76] and not n[j, 77]]
    through = [j for j in ours if n[j, 80] and not n[j, 81]]
    combat = [j for j in ours if n[j, 80] or n[j, 82]]
    enemy_life = round(16 * n[2 - int(row["actor"]), 0])
    if row["ask"] == "ChooseTarget":
        source = name(int(ptr[0, 3]))
        purpose = role(source)
        if purpose == "pump" and not opposed:
            picks = [i for i in range(k) if ref(i) in ours]
            if picks:

                def target(i):
                    j = ref(i)
                    return (
                        j in through,
                        j in combat,
                        j in ready,
                        infect(j),
                        n[j, 26] > 0,
                        power(j),
                        i == b,
                    )

                best = max(picks, key=target)
                if best != b:
                    return "focus", best
        if purpose in ("burn", "remove") and not stack.size:
            face = next((i for i in range(k) if ref(i) == 2 - row["actor"]), None)
            if (
                purpose == "burn"
                and face is not None
                and enemy_life <= damage(source)
                and face != b
            ):
                return "finish", face
            picks = [
                i
                for i in range(k)
                if ref(i) in enemy
                and (purpose == "remove" or health(ref(i)) <= damage(source))
            ]
            if picks:

                def threat(i):
                    j = ref(i)
                    return (bool(n[j, 80]), infect(j), power(j), mv(j), i == b)

                best = max(picks, key=threat)
                if best != b and power(ref(best)) >= 2:
                    return "remove", best
        return None
    if row["ask"] == "DeclareAttackers":
        if (
            own
            and k == 2
            and not n[ref(b), 76]
            and (infect(ref(b)) or power(ref(b)) > 0)
        ):
            hand = np.flatnonzero(objects & (c[:, 0] == 2) & (c[:, 1] == 1))
            # The second pointer of an attack names the defending player.
            if (
                ptr[start + b, 1] == 255
                and ptr[start + 1 - b, 1] != 255
                and (infect(ref(b)) or any(role(name(j)) == "pump" for j in hand))
            ):
                return "pressure", 1 - b
        return None
    spells = [i for i in range(k) if c[start + i, 8] == CAST and ref(i) != 255]
    passes = [i for i in range(k) if c[start + i, 7] == PASS]
    if not spells or not passes:
        return None
    hold = passes[0]

    def kind(i):
        return role(name(ref(i)))

    proactive = own and phase in (4, 10) and not stack.size
    lands = [i for i in range(k) if c[start + i, 8] == 1]
    threats = [i for i in spells if kind(i) == "body"]

    def instead():
        if proactive:
            if lands:
                return lands[0]
            if threats:
                return max(threats, key=lambda i: mv(ref(i)))
        return hold

    # Defending one's own spell can be worth two cards. A cheap opposing
    # spell on an otherwise empty stack gets a separate wait line.
    if opposed:
        if (
            b in spells
            and kind(b) == "counter"
            and len(stack) == 1
            and mv(stack[0]) <= 2
        ):
            return "save_counter", hold
        if b == hold and any(mv(j) >= 3 and c[j, 2] == 2 for j in stack):
            counters = [i for i in spells if kind(i) == "counter"]
            if counters:
                return "contest", min(counters, key=lambda i: mv(ref(i)))
        return None
    if stack.size:
        return None
    if b in spells:
        mode = kind(b)
        if mode == "protect":
            return "save_protection", instead()
        if (
            mode == "pump"
            and not (phase == 7 and combat)
            and not (
                phase == 4
                and own
                and ready
                and "main phase" in name(ref(b))
                and not lands
            )
        ):
            return "save_pump", instead()
        if (
            mode in ("burn", "remove")
            and not combat
            and (mode != "burn" or damage(name(ref(b))) < enemy_life)
            and (phase in (2, 3, 5) or (proactive and (lands or threats)))
        ):
            return "develop_first", instead()
        if proactive and mode == "dig" and threats and phase == 4 and not lands:
            return "deploy", max(threats, key=lambda i: mv(ref(i)))
    pumps = [i for i in spells if kind(i) == "pump"]
    if (
        b == hold
        and pumps
        and (
            (own and through and phase == 7)
            or (own and phase == 4 and ready and any(infect(j) for j in ready))
        )
    ):
        return "boost", max(pumps, key=lambda i: "main phase" in name(ref(i)))
    if b == hold and not own and phase == 6 and any(n[j, 80] for j in enemy):
        removal = [i for i in spells if kind(i) in ("burn", "remove")]
        if removal:
            return "intercept", min(removal, key=lambda i: mv(ref(i)))
    return None


MAX_PROMPTS = 8
MAX_EDITS = 3
MARGIN = 0.024


def public(row, seat, turn):
    if (
        row["actor"] != seat
        or row["turn"] != turn
        or any(k in row for k in ("truth", "end", "winner", "seed", "sampled_opponent"))
    ):
        raise ValueError("wrong visible turn")
    return {k: row[k] for k in ("actor", "turn", "base", "ask", "x")}


def extend(trace, path, seat, turn):
    """Apply the rule to successive menus up to the next changed action.

    Once an action differs, the remaining trace is stale. Discard it and
    ask the simulator again with this longer prefix on the same draw.
    """
    if (
        not 1 <= len(path) <= MAX_PROMPTS + 1
        or not len(path) - 1 <= len(trace) <= MAX_PROMPTS
    ):
        raise ValueError("truncated turn policy")
    prefix = path[:1]
    changes = 0
    for i, row in enumerate(trace):
        public(row, seat, turn)
        action = policy(row) if changes < MAX_EDITS else None
        pick = action[1] if action else row["base"]
        if i + 1 < len(path) and pick != path[i + 1]:
            raise ValueError("changed sampled prefix")
        prefix.append(pick)
        if pick != row["base"]:
            changes += 1
            if i + 1 >= len(path):
                return prefix
    return path


def rollout(pilot, host, root, alternative, salt, depth):
    """Discover and execute a causal policy independently in this draw."""
    seat = pilot.seat
    turn = root["turn"]
    path = [alternative]
    for _ in range(MAX_EDITS + 1):
        draft = host.ask("beam", salt, [path], 0, {})
        pilot.cost["drafts"] += 1
        if isinstance(draft, dict):
            return dict(salt=salt, error=draft["error"])
        if "error" in draft[0]:
            return dict(salt=salt, error=draft[0]["error"])
        updated = extend(draft[0]["trace"], path, seat, turn)
        if updated == path:
            break
        path = updated
    else:
        raise ValueError("too many policy revisions")
    arms = host.ask("beam", salt, [[root["base"]], path], depth, {})
    if isinstance(arms, dict):
        return dict(salt=salt, error=arms["error"])
    if len(arms) != 2:
        raise ValueError("missing teacher comparison")
    for a in arms:
        if "error" in a:
            return dict(salt=salt, error=a["error"])
    trace = [public(r, seat, turn) for r in arms[1]["trace"]]
    if extend(trace, path, seat, turn) != path:
        raise ValueError("unstable policy evaluation")
    v = pilot.policy.rater.values([a["state"] for a in arms], seat)
    if not np.isfinite(v).all() or len(v) != 2:
        raise ValueError("invalid comparison")
    pilot.cost["paired"] += 1
    return dict(salt=salt, values=v.tolist(), path=path, trace=trace)


def better(trials):
    diffs = [t["values"][1] - t["values"][0] for t in trials if "values" in t]
    return len(diffs) == 2 and min(diffs) >= -0.01 and sum(diffs) >= 2 * MARGIN


def record(pilot, row, index, pick):
    choices = [row["base"], pick]
    return dict(
        index=index,
        turn=row["turn"],
        ask=row["ask"],
        observation=fingerprint(row),
        choices=choices,
        names=[describe(row, j, pilot.policy.names) for j in choices],
        chosen=row["base"],
        trials=[],
        horizon=2,
    )


def follow(pilot, row, index):
    p = pilot.intent
    if row["turn"] != p["turn"]:
        pilot.intent = None
        return None
    # The simulated policy reverts to the teacher after the same limits.
    seen = p["intent"]["live"]
    if len(seen) >= MAX_PROMPTS or p["intent"]["edits"] >= MAX_EDITS:
        return row["base"]
    seen.append(dict(index=index, row=public(row, pilot.seat, p["turn"])))
    a = policy(row)
    if a is None:
        return row["base"]
    k, pick = a
    entry = record(pilot, row, index, pick)
    entry.update(
        chosen=pick,
        intent_from=p["index"],
        rule=k,
        trials=[
            dict(salt=t["salt"], values=t["values"])
            for t in p["trials"]
            if "values" in t
        ],
    )
    pilot.probes.append(entry)
    p["intent"]["edits"] += 1
    pilot.cost["overrides"] += 1
    pilot.cost["policy_followed"] += 1
    return pick


def decide(pilot, host, row, prev, index):
    if pilot.intent is not None:
        result = follow(pilot, row, index)
        if result is not None:
            return result
    cfg = pilot.policy.cfg
    eligible = (
        not pilot.done()
        and row["turn"] >= cfg["first"]
        and row["turn"] > pilot.follow_through
        and row["turn"] != pilot.exhausted_turn
        and pilot.cost["policy_trials"] < 6
        and row["turn"] not in pilot.intent_turns
        and pilot.pending is None
    )
    old = len(pilot.probes)
    result = pilot.primary(host, row, prev, index)
    if (
        not eligible
        or result != row["base"]
        or pilot.pending is not None
        or row["turn"] == pilot.exhausted_turn
    ):
        return result
    proposed = policy(row)
    if proposed is None:
        return result
    rule, pick = proposed
    pilot.intent_turns.add(row["turn"])
    pilot.cost["policy_trials"] += 1
    p = record(pilot, row, index, pick)
    p["intent"] = dict(
        rule=rule, root=public(row, pilot.seat, row["turn"]), live=[], edits=0
    )
    rng = random.Random("contingent-v1:" + p["observation"])
    for _ in range(4):
        t = rollout(pilot, host, row, pick, rng.getrandbits(56), p["horizon"])
        p["trials"].append(t)
        if "error" in t:
            pilot.cost["policy_errors"] += 1
            if t["error"] == "long priority window":
                pilot.exhausted_turn = row["turn"]
                break
            if t["error"] in UNSAMPLEABLE:
                break
        elif (
            t["values"][1] - t["values"][0] < -0.01
            or sum("values" in z for z in p["trials"]) == 2
        ):
            break
    if len(pilot.probes) > old:
        prior = pilot.probes.pop()
        if prior["index"] != index or prior["chosen"] != row["base"]:
            raise ValueError("conflicting ordinary move")
        p["ordinary"] = prior
    pilot.probes.append(p)
    if better(p["trials"]):
        pilot.intent = p
        pilot.cost["policy_accepted"] += 1
        pilot.cost["overrides"] += 1
        p["chosen"] = pick
        return pick
    return result


def verify(data, seat):
    """Reject a sample or live action that did not follow this same policy."""
    expected = {}
    examined = set()
    bound = -1
    for p in data["probes"]:
        if "intent_from" in p:
            if p != expected.pop(p["index"], None):
                raise ValueError("unmatched policy step")
            continue
        if p["turn"] <= bound:
            raise ValueError("overlapping policy")
        if "intent" not in p:
            continue
        info = p["intent"]
        root = public(info["root"], seat, p["turn"])
        action = policy(root)
        if (
            p["turn"] in examined
            or len(examined) >= 6
            or p["horizon"] != 2
            or p["observation"] != fingerprint(root)
            or p["ask"] != root["ask"]
            or p["choices"][0] != root["base"]
            or len(p["choices"]) != 2
            or action != (info["rule"], p["choices"][1])
            or not 1 <= len(p["trials"]) <= 4
        ):
            raise ValueError("invalid turn policy")
        examined.add(p["turn"])
        rng = random.Random("contingent-v1:" + p["observation"])
        support = []
        stopped = False
        for t in p["trials"]:
            if stopped or t["salt"] != rng.getrandbits(56):
                raise ValueError("unexpected draw")
            if "error" in t:
                if "values" in t:
                    raise ValueError("failed draw scored")
                stopped = (
                    t["error"] in UNSAMPLEABLE or t["error"] == "long priority window"
                )
                continue
            v = np.asarray(t["values"])
            path = t["path"]
            if (
                v.shape != (2,)
                or not np.isfinite(v).all()
                or np.any((v < 0) | (v > 1))
                or not path
                or path[0] != action[1]
                or extend(t["trace"], path, seat, p["turn"]) != path
            ):
                raise ValueError("incorrect sampled continuation")
            support.append(dict(salt=t["salt"], values=t["values"]))
            stopped = len(support) == 2 or v[1] - v[0] < -0.01
        accepted = better(p["trials"])
        if (
            p["chosen"] != p["choices"][int(accepted)]
            or (not stopped and len(p["trials"]) < 4)
            or (not accepted and info["live"])
            or len(info["live"]) > MAX_PROMPTS
        ):
            raise ValueError("unsupported turn policy")
        if accepted:
            bound = p["turn"]
        prev = p["index"]
        edits = 0
        names = None
        for step in info["live"]:
            i = step["index"]
            if i <= prev or i >= data["prompts"] or edits >= MAX_EDITS:
                raise ValueError("invalid policy horizon")
            prev = i
            r = public(step["row"], seat, p["turn"])
            act = policy(r)
            if act is None:
                continue
            edits += 1
            choices = [r["base"], act[1]]
            if names is None:
                names = ["unknown"] + json.loads(Path("names.json").read_text())
            expected[i] = dict(
                index=i,
                turn=r["turn"],
                ask=r["ask"],
                rule=act[0],
                observation=fingerprint(r),
                choices=choices,
                chosen=act[1],
                names=[describe(r, j, names) for j in choices],
                horizon=2,
                trials=support,
                intent_from=p["index"],
            )
        if edits != info["edits"]:
            raise ValueError("incorrect live edit count")
    if expected:
        raise ValueError("missing policy step")


class Replay:
    """Check even unchanged prompts against the original v115 executable."""

    def __init__(self, data):
        self.seat = data["seat"]
        self.starts = {
            p["index"]: p
            for p in data["probes"]
            if "intent" in p and p["chosen"] != p["choices"][0]
        }
        self.active = None

    def check(self, index, row, pick):
        if index in self.starts:
            self.finish()
            p = self.starts.pop(index)
            if (
                p["intent"]["root"] != public(row, self.seat, p["turn"])
                or p["chosen"] != pick
            ):
                raise ValueError("policy root mismatch")
            self.active = p
            self.seen = 0
            self.edits = 0
            return
        if self.active is None:
            return
        if row["turn"] != self.active["turn"]:
            self.finish()
            return
        if row["actor"] != self.seat:
            return
        choice = row["base"]
        if self.seen < MAX_PROMPTS and self.edits < MAX_EDITS:
            steps = self.active["intent"]["live"]
            if self.seen >= len(steps) or steps[self.seen] != dict(
                index=index, row=public(row, self.seat, self.active["turn"])
            ):
                raise ValueError("policy trace mismatch")
            self.seen += 1
            proposal = policy(row)
            if proposal:
                self.edits += 1
                choice = proposal[1]
        if pick != choice:
            raise ValueError("policy choice mismatch")

    def finish(self):
        if self.active is not None and self.seen != len(self.active["intent"]["live"]):
            raise ValueError("unreached policy input")
        self.active = None
