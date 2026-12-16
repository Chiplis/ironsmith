"""Replan after a move using paired forecasts of the next visible position."""

from collections import Counter, deque
from pathlib import Path
import json
import random
import numpy as np

from jepa_features import unpack, CAST, PASS, STACK, BATTLE
from jepa_advantage import describe
from jepa_position import Rater
from jepa_worlds import fingerprint, check_root, UNSAMPLEABLE

ROUND_MODELS = ("rounds", "round-jepa", "round-control", "round-mix", "imminent")
VIEW_MODELS = ("views-guide", "views-opposed", "reversal")


def options(row):
    """Choose distinct spells, combat assignments and target choices."""
    if row["ask"] not in (
        "ChooseTarget",
        "DeclareAttackers",
        "DeclareBlockers",
        "Priority",
        "ChooseCards",
        "May",
        "ChooseModes",
    ):
        return []
    if "truth" in row:
        raise ValueError("hidden labels")
    raw = bytes.fromhex(row["x"])
    base = row["base"]
    if raw[0] != 4 or raw[5] or not 0 <= base < raw[4]:
        raise ValueError("invalid choice")
    if row["ask"] != "Priority":
        return [i for i in range(raw[4]) if i != base][:6]
    d = unpack([raw])
    slots = slice(raw[3], raw[3] + raw[4])
    cats = d["cats"][0, slots]
    if cats[base, 8] != CAST:
        return []
    ids = d["ptrs"][0, slots, 0]

    def key(i):
        j = ids[i]
        return (
            (
                int(d["card"][0, j]) or -int(j),
                int(d["cats"][0, j, 0]),
                float(d["nums"][0, raw[3] + i, 11]),
            )
            if j != 255
            else None
        )

    seen = {key(base)}
    picks = []
    for i in range(raw[4]):
        if cats[i, 8] == CAST and key(i) not in seen:
            picks.append(i)
            seen.add(key(i))
    return picks[:4]


def legacy_forecast(h, row, salt, choices, horizon):
    """Reference path using the archived per-prompt actor on sampled nodes."""
    world = h.ask("world", salt, {})
    if "error" in world:
        return world
    if world.get("node", 0) <= 0 or world.get("base") != row["base"]:
        return dict(error="changed teacher")
    check_root(row, world)
    result = []
    for move in choices:
        cur = h.ask("branch", move, world["node"])
        while "x" in cur and (
            cur["turn"] <= row["turn"] + horizon or cur["actor"] != row["actor"]
        ):
            if cur.get("node", 0) <= 0 or "truth" in cur:
                raise ValueError("invalid branch")
            cur = h.ask("branch", cur["base"], cur["node"])
        if "error" in cur:
            return cur
        result.append(cur)
    return result


def tempo_options(row, flexible=False):
    """Consider windows the teacher skips, including land sequencing and responses."""
    picks = options(row)
    if row["ask"] != "Priority":
        return picks
    raw = bytes.fromhex(row["x"])
    data = unpack([raw])
    c, n = data["cats"][0], data["nums"][0]
    kind = data["kind"][0]
    start = raw[3]
    base = row["base"]
    cats = c[start : start + raw[4]]
    pointers = data["ptrs"][0, start : start + raw[4], 0]
    step = c[0, 3]
    active = bool(n[1:3, 18] @ n[1:3, 19])
    stack = (kind == 3) & (c[:, 0] == STACK)
    enemy_stack = (stack & (c[:, 2] == 2)).any()
    field = (kind == 3) & (c[:, 0] == BATTLE)
    hostile = (field & (c[:, 2] == 2) & (n[:, 5] > 0)).any()
    land = cats[base, 8] == 1
    passed = cats[base, 7] == PASS
    if not passed and not land and not flexible:
        # Saving a card can be stronger than spending it in the first window.
        if cats[base, 8] == CAST and (enemy_stack or step in (2, 3, 5, 6, 7, 9, 11)):
            picks.extend(i for i in range(raw[4]) if cats[i, 7] == PASS)
        return picks
    keys = set()

    def key(i):
        j = pointers[i]
        if j == 255:
            return None
        return int(data["card"][0, j]) or -int(j), float(n[start + i, 11])

    keys.add(key(base))
    keys.update(key(i) for i in picks)
    for i in range(raw[4]):
        if i == base or key(i) in keys:
            continue
        typ = cats[i, 8]
        allowed = False
        if land:
            allowed = typ == 1 and row["turn"] <= 7
        elif flexible and not passed and cats[i, 7] == PASS:
            allowed = bool(
                enemy_stack or step in (2, 3, 5, 6, 7, 9, 11) or cats[base, 8] == 3
            )
        elif typ == CAST:
            allowed = enemy_stack or (
                not stack.any()
                and (
                    step in (6, 7, 11)
                    or (active and step in (4, 10) and (hostile or flexible))
                )
            )
        elif typ == 3 and not stack.any():
            # Non-mana abilities are distinct from tapping for payment.
            allowed = (active and step in (4, 7, 10)) or (
                not active and step in (7, 11)
            )
        if allowed:
            picks.append(i)
            keys.add(key(i))
    return picks[:4]


def interrupt_options(row, moves):
    """Try available abilities before mana is spent or while a reply is possible."""
    if row["ask"] != "Priority":
        return moves
    if "truth" in row:
        raise ValueError("hidden labels")
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c, n = d["cats"][0], d["nums"][0]
    start, count = raw[3:5]
    if c[start + row["base"], 7] != PASS:
        return moves
    stack = (d["kind"][0] == 3) & (c[:, 0] == STACK)
    response = bool((stack & (c[:, 2] == 2)).any())
    step = c[0, 3]
    active = bool(n[1:3, 18] @ n[1:3, 19])
    # The opponent's upkeep precedes their draw and sorcery-speed plays.
    # Combat abilities can matter before attackers or blockers are declared.
    empty = not stack.any() and (step in (2, 6) if not active else step == 5)
    if not response and not empty:
        return moves
    picks = list(moves)
    for i in range(count):
        if i not in picks and c[start + i, 8] == 3:
            picks.append(i)
            if len(picks) == len(moves) + 2:
                break
    return picks


def sequence_options(row, moves):
    """Consider playing a spell or using an ability before the default play.

    A different land or spell can unlock later plays, but so can delaying
    the land until after a draw, or using a permanent before spending mana.
    Keep the usual guide choices first. Only try changing the order of
    proactive plays during the acting player's main phase on an empty stack.
    """
    if row["ask"] != "Priority":
        return moves
    if "truth" in row:
        raise ValueError("hidden labels")
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c, n = d["cats"][0], d["nums"][0]
    start, count = raw[3:5]
    base = row["base"]
    kind = c[start : start + count, 8]
    if (
        c[0, 3] not in (4, 10)
        or not n[1:3, 18] @ n[1:3, 19]
        or ((d["kind"][0] == 3) & (c[:, 0] == STACK)).any()
        or kind[base] not in (1, CAST, 3)
    ):
        return moves

    def key(i):
        k = start + i
        j = int(d["ptrs"][0, k, 0])
        # Same-name permanents can have different attachments or counters.
        # Preserve each separately and distinguish abilities by their index.
        return int(kind[i]), j, float(n[k, 11])

    seen = {key(i) for i in [base, *moves]}
    result = list(moves)
    for i in range(count):
        candidate = key(i)
        if (
            kind[i] in (1, CAST, 3)
            and (kind[i] != kind[base] or kind[i] == 3)
            and candidate not in seen
        ):
            result.append(i)
            seen.add(candidate)
            if len(result) == len(moves) + 3:
                break
    return result


def hold_option(row, texts):
    """Allow the player to save an answer or move it to another window."""
    if row["ask"] != "Priority":
        return None
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c = d["cats"][0]
    start = raw[3]
    i = start + row["base"]
    if c[0, 3] not in (4, 10) or c[i, 8] != CAST:
        return None
    ref = d["ptrs"][0, i, 0]
    if ref == 255:
        return None
    text = texts[d["card"][0, ref]]
    if not any(
        word in text
        for word in (
            "type: instant",
            "flash",
            "target ",
            "destroy all",
            "exile all",
            "each creature",
            "each player",
            "all creatures",
            "sacrifice a",
        )
    ):
        return None
    return next((j for j in range(raw[4]) if c[start + j, 7] == PASS), None)


def choose(estimates, margin, minimum=-0.01):
    """Intervene only for an improvement shared by all sampled futures."""
    v = np.asarray(estimates)
    if v.ndim != 2 or v.shape[1] < 2 or len(v) < 2 or not np.isfinite(v).all():
        raise ValueError("invalid forecasts")
    delta = v - v[:, :1]
    gain = delta.mean(0)
    if not -1 <= minimum <= 1:
        raise ValueError("invalid minimum paired gain")
    gain[1:][delta[:, 1:].min(0) < minimum] = -np.inf
    i = int(gain.argmax())
    return i if gain[i] >= margin else 0


def opportunities(probe):
    """Identify ways to make progress when a short forecast prefers waiting."""
    origin = probe["names"][0].split()[0]
    if origin in ("Pick", "Mode", "Stay", "NoBlock"):
        return list(range(1, len(probe["choices"])))
    if origin in ("CastSpell", "Pass", "ActivateAbility"):
        return [
            j
            for j, name in enumerate(probe["names"][1:], 1)
            if name.startswith("ActivateAbility ")
            or (origin != "CastSpell" and name.startswith("CastSpell "))
        ]
    return []


def initiative_choice(estimates, margin, names):
    """Charge a different opportunity cost to each kind of intervention."""
    v = np.asarray(estimates, dtype=float)
    if (
        v.ndim != 2
        or len(v) < 2
        or v.shape[1] != len(names)
        or len(names) < 2
        or not np.isfinite(v).all()
        or not 0 < margin <= 1
    ):
        raise ValueError("invalid initiative comparison")
    teacher = names[0].split()[0]
    delta = v[:, 1:] - v[:, :1]
    surplus = delta.mean(0)
    for j, name in enumerate(names[1:]):
        candidate = name.split()[0]
        cost = margin
        minimum = -0.01
        if teacher == "CastSpell" and candidate == "Pass":
            cost, minimum = 2 * margin, margin
        elif teacher == "PlayLand" or teacher == "Block":
            cost, minimum = 1.35 * margin, margin / 2
        elif (
            teacher in ("Pass", "CastSpell") and candidate == "ActivateAbility"
        ) or teacher in ("Stay", "Mode"):
            cost, minimum = 0.55 * margin, 0.0
        elif teacher == "Pick":
            cost = 0.8 * margin
        if delta[:, j].min() < minimum:
            surplus[j] = -np.inf
        else:
            surplus[j] -= cost
    i = int(surplus.argmax())
    return 1 + i if surplus[i] >= 0 else 0


def distribution_choice(estimates, margin):
    """Return None to request another paired draw, or an action index."""
    scores = np.asarray(estimates, dtype=float)
    if (
        scores.ndim != 2
        or not 2 <= len(scores) <= 4
        or scores.shape[1] < 2
        or not np.isfinite(scores).all()
        or not 0 < margin <= 1
    ):
        raise ValueError("invalid draw panel")
    change = scores[:, 1:] - scores[:, :1]
    # Replicated clear improvements can be accepted immediately. Spend
    # additional samples when the evidence depends on which hand was drawn.
    if len(scores) == 2:
        best = choose(scores, margin)
        if best and change[:, best - 1].min() >= margin / 2:
            return best
    gain = change.mean(0)
    favorable = (change >= margin / 3).sum(0)
    downside = (change < -0.01).sum(0)
    if len(scores) < 4:
        feasible = (favorable >= 1) & (gain >= -margin) & (downside <= 1)
        if not feasible.any():
            return 0
        if len(scores) == 3 and (favorable == 3).any():
            best = choose(scores, margin)
            if best and favorable[best - 1] == 3:
                return best
        return None
    # A result that only helps against one sampled opponent is too
    # fragile. Penalize losses, including a loss masked by one large win.
    risk = np.maximum(-change, 0).mean(0)
    adjusted = gain - 0.5 * risk
    adjusted[(favorable < 2) | (downside > 1)] = -np.inf
    best = int(adjusted.argmax())
    return best + 1 if adjusted[best] >= margin else 0


def needs_review(probe, rival):
    """Spend reply searches on mana, activations and optional effects."""
    return probe["ask"] == "May" or any(
        probe["names"][j].startswith(("PlayLand ", "ActivateAbility "))
        for j in (0, rival)
    )


def pressure_margin(scores, margin):
    """Scale the required gain relative to the teacher's remaining win chance."""
    baseline = np.mean([s[0] for s in scores])
    if not 0 <= baseline <= 1 or not 0 < margin <= 1:
        raise ValueError("invalid win chance or margin")
    return float(margin * np.clip(baseline * 2, 0.25, 1.5))


def cascade_choice(short, long, margin):
    """Favor a lasting advantage and veto a convincing opposing reply."""
    scores = np.asarray([short, long], dtype=float)
    if scores.ndim != 2 or scores.shape[1] < 2 or not np.isfinite(scores).all():
        raise ValueError("invalid temporal comparison")
    now, later = scores - scores[:, :1]
    gain = 0.4 * now + 0.6 * later
    gain[(now < -0.025) | (later < -0.015)] = -np.inf
    i = int(gain.argmax())
    return i if gain[i] >= margin else 0


def resource_risk(pair, seat):
    """Detect a line giving up mana or board development for immediate value."""
    if len(pair) != 2 or any("truth" in r or "error" in r for r in pair):
        raise ValueError("invalid pair")
    if any("winner" in r for r in pair):
        return False
    if any(r["actor"] != seat for r in pair):
        raise ValueError("wrong resource perspective")
    d = unpack([bytes.fromhex(r["x"]) for r in pair])
    n, c = d["nums"], d["cats"]
    field = (d["kind"] == 3) & (c[:, :, 0] == BATTLE) & (c[:, :, 2] == 1)
    mana = (field & (n[:, :, 8] > 0)).sum(1)
    bodies = (field & (n[:, :, 5] > 0)).sum(1)
    return bool(
        (mana[1] < mana[0] and mana[1] < 4)
        or (bodies[1] < bodies[0] and bodies[1] == 0)
    )


def proactive(row):
    """Route choices by the actor's proposed play and public stack."""
    if "truth" in row:
        raise ValueError("hidden labels")
    if row["ask"] != "Priority":
        return row["ask"] == "May"
    raw = bytes.fromhex(row["x"])
    d = unpack([raw])
    c, n = d["cats"][0], d["nums"][0]
    if ((d["kind"][0] == 3) & (c[:, 0] == STACK)).any():
        return False
    action = c[raw[3] + row["base"], 8]
    if action in (1, 3):
        return True
    return bool(action == CAST and c[0, 3] in (4, 10) and n[1:3, 18] @ n[1:3, 19])


class TurnPlanner:
    def __init__(self, root, cfg):
        model = cfg["value"]
        self.rater = Rater(
            root / "position.pt",
            (
                "both"
                if model
                in (
                    "mix",
                    "race",
                    "dual",
                    "opposed",
                    "table",
                    "cards",
                    "temporal",
                    "temporal-far",
                    *ROUND_MODELS,
                    *VIEW_MODELS,
                )
                else model
            ),
        )
        self.belief = None
        self.history = None
        if cfg.get("hand_history"):
            from jepa_hand_game import prior

            self.history = prior(root, cfg)
        if cfg.get("posterior"):
            from jepa_posterior import Posterior

            self.belief = Posterior(root / "hand.pt")
        if model in ("race", "mix", "views-guide"):
            from jepa_race import RaceRater

            paired = RaceRater(root / "race.pt")
            self.rater = paired if model == "race" else Mixed(self.rater, paired)
        if model == "reversal":
            from jepa_reversal import Reversal

            self.rater = Reversal(root, root / "reversal-38" / "reversal.json")
        if model in ("table", "cards"):
            from jepa_table import TableRater

            table = TableRater(root / "table.pt")
            self.rater = Mixed(self.rater, table) if model == "table" else table
        if model in ("dual", "opposed", "views-opposed"):
            from jepa_dual import DualRater

            paired = DualRater(root / "dual.pt")
            self.rater = Mixed(self.rater, paired) if model == "dual" else paired
        if model in ROUND_MODELS:
            from jepa_rollforward import Rollforward

            variant = {
                "round-jepa": "jepa",
                "round-control": "control",
                "imminent": "jepa",
            }.get(model, "all")
            paired = Rollforward(root / "rollforward.pt", variant)
            if model == "imminent":
                self.alert = paired
            else:
                self.rater = (
                    Mixed(paired, self.rater) if model == "round-mix" else paired
                )
        if cfg.get("contrast"):
            from jepa_contrast import Contrast

            if (
                cfg.get("value") != "mix"
                or not cfg.get("transformer")
                or cfg.get("card_mode") != "leaf"
                or cfg.get("impact")
            ):
                raise ValueError(
                    "paired leaf scoring requires the mixed guide and a frozen encoder"
                )
            self.rater = Contrast(root, cfg["contrast"], cfg["transformer"])
        elif cfg.get("transformer"):
            from jepa_card_player import CardPlayer, model_path

            self.rater = CardPlayer(self.rater, model_path(root, cfg["transformer"]))
            if cfg.get("impact"):
                from jepa_impact import serving

                self.impact = serving(root, cfg)
        self.names = ["unknown"] + json.loads(Path("names.json").read_text())
        if cfg.get("profile") in ("patience", "reserve", "timing"):
            text = json.loads(Path("texts.json").read_text())
            self.texts = [text.get(n, "").lower() for n in self.names]
        self.cfg = cfg
        if cfg.get("windows"):
            from jepa_windows import Raters

            if model != "both" or cfg.get("profile") != "resources":
                raise ValueError("windows require the standard resource evaluator")
            self.window_raters = Raters(root, self.rater)
        self.gate = None
        if cfg.get("gate"):
            if cfg.get("profile") not in ("route", "guide") or cfg.get("formation"):
                raise ValueError("intervention gate requires route or guide search")
            from jepa_gate import Gate

            self.gate = Gate(root)
            cfg = dict(cfg, gate=False)
        if cfg.get("profile") == "route":
            if (
                model != "mix"
                or not cfg.get("width")
                or cfg.get("formation")
                or not cfg.get("condition")
                or cfg.get("posterior")
                or cfg.get("horizon")
            ):
                raise ValueError(
                    "route requires mixed values and joint conditioned guide search"
                )
            self.experts = {
                False: TurnPlanner(root, dict(cfg, profile="guide")),
                True: TurnPlanner(
                    root,
                    dict(cfg, profile="resources", width=0, value="both", margin=0.029),
                ),
            }

    def new(self, seat):
        if self.cfg.get("windows"):
            from jepa_windows import Windows

            return Windows(Pilot(self, seat), self.window_raters)
        return Pilot(self, seat)


class Mixed:
    def __init__(self, control, paired):
        self.control, self.paired = control, paired

    def values(self, states, seat):
        return 0.65 * self.control.values(states, seat) + 0.35 * self.paired.values(
            states, seat
        )


class Pilot:
    def __init__(self, policy, seat):
        self.seat = seat
        self.policy = policy
        self.experts = getattr(policy, "experts", None)
        self.gate = getattr(policy, "gate", None)
        self.seen = set()
        self.probes = []
        self.cost = Counter()
        self.pending = None
        self.formation = deque()
        self.beam = deque()
        self.intent = None
        self.intent_turns = set()
        self.hand_memory = None
        if policy is not None and policy.cfg.get("hand_history"):
            from jepa_hand_player import Memory

            self.hand_memory = Memory(seat)
        self.early = set()
        self.exhausted_turn = None
        self.follow_through = -1
        self.reserve = None
        if policy is not None and policy.cfg.get("profile") in ("reserve", "timing"):
            from jepa_reserve import Reserve

            self.reserve = Reserve()

    @property
    def sample(self):
        return (
            "opposed"
            if self.policy.cfg.get("value")
            in ("dual", "opposed", *ROUND_MODELS, *VIEW_MODELS)
            else "conditioned"
        )

    def done(self):
        return (
            not self.formation
            and not self.beam
            and self.intent is None
            and self.pending is None
            and (self.reserve is None or self.reserve.origin is None)
            and len(self.probes) >= self.policy.cfg["budget"]
        )

    def decide(self, h, row, prev, index):
        if "truth" in row or row["actor"] != self.seat or row.get("node", 0) != 0:
            raise ValueError("not the acting player")
        if self.hand_memory is not None:
            self.hand_memory.observe(row)
        if self.policy.cfg.get("intent"):
            from jepa_intent import decide

            return decide(self, h, row, prev, index)
        if self.policy.cfg.get("endings"):
            from jepa_endings import review

            before = len(self.probes)
            pending = self.pending
            move = self.primary(h, row, prev, index)
            if (
                len(self.probes) > before
                and self.pending is None
                and self.probes[-1] is not pending
                and self.exhausted_turn != row["turn"]
                and "follow_through" not in self.probes[-1]
            ):
                return review(self, h, self.probes[-1])
            return move
        if self.policy.cfg.get("develop"):
            from jepa_develop import assess

            cfg = self.policy.cfg
            pending = self.pending
            eligible = (
                not self.done()
                and row["turn"] >= cfg["first"]
                and row["turn"] > self.follow_through
                and row["turn"] != self.exhausted_turn
                and len(self.early) < 10
                and not pending
            )
            move = self.primary(h, row, prev, index)
            if (
                eligible
                and self.pending is None
                and row["turn"] != self.exhausted_turn
                and move == row["base"]
            ):
                return assess(self, h, row, index)
            return move
        if self.policy.cfg.get("profile") == "beam":
            from jepa_beam import follow, search

            if self.beam:
                planned = follow(self, row, index)
                if planned is not None:
                    return planned
            before = len(self.probes)
            result = self.primary(h, row, prev, index)
            if (
                result != row["base"]
                or len(self.probes) == before
                or row["turn"] == self.exhausted_turn
                or self.cost["beams"] >= 8
                or row["turn"] < 2
                or row["ask"]
                not in (
                    "DeclareAttackers",
                    "DeclareBlockers",
                    "Priority",
                    "ChooseTarget",
                )
            ):
                return result
            p = self.probes[-1]
            if not any("values" in t for t in p["trials"]):
                return result
            self.cost["beams"] += 1
            proposal = {**p, "trials": []}
            move = search(
                self, h, proposal, random.Random("beam-v1:" + p["observation"])
            )
            if "beam" in proposal:
                self.probes[-1] = dict(proposal, initial=p)
            else:
                p["beam_search"] = proposal["beam_search"]
            return move
        if self.experts is not None or self.gate is not None:
            # Both experts share one set of repeated choices, a single
            # budget, and all pending commitments inside this duel.
            if self.experts is not None:
                self.policy = self.experts[proactive(row)]
            before = len(self.probes)
            continuation = self.pending
            answer = self.primary(h, row, prev, index)
            if len(self.probes) > before:
                p = self.probes[-1]
                p.setdefault("expert", self.policy.cfg["profile"])
                # A linked action has already passed the gate as part of
                # its parent's plan. Don't score it as a fresh decision.
                if (
                    self.gate is not None
                    and answer != row["base"]
                    and p is not continuation
                ):
                    p["support"] = self.gate(p)
                    if p["support"] < 0.5:
                        p.update(rejected=answer, chosen=row["base"])
                        self.cost["overrides"] -= 1
                        self.cost["vetoed"] += 1
                        self.pending = None
                        if "follow_through" in p:
                            self.follow_through = -1
                            p.pop("follow_through")
                        if "screen" in p:
                            self.cost["recoveries"] -= 1
                        return row["base"]
            if self.pending is not None:
                self.pending.setdefault("expert", self.policy.cfg["profile"])
            return answer
        if self.reserve is not None:
            if row["turn"] <= self.follow_through or row["turn"] == self.exhausted_turn:
                return self.primary(h, row, prev, index)
            move = self.reserve.follow(self, row, index)
            if move is not None:
                return move
            cfg = self.policy.cfg
            if (
                not self.done()
                and not self.pending
                and row["turn"] >= cfg["first"]
                and row["ask"] == "Priority"
                and (not cfg["asks"] or "Priority" in cfg["asks"])
            ):
                move = self.primary(h, row, prev, index)
                if (
                    move == row["base"]
                    and self.pending is None
                    and row["turn"] != self.exhausted_turn
                ):
                    return self.reserve.consider(self, h, row, index)
                return move
        if self.policy.cfg.get("profile") == "outlook":
            from jepa_outlook import explore

            before = len(self.probes)
            selected = self.primary(h, row, prev, index)
            if (
                selected == row["base"]
                and len(self.probes) > before
                and self.pending is None
                and self.exhausted_turn != row["turn"]
            ):
                return explore(self, h, self.probes[-1])
            return selected
        if self.policy.cfg.get("profile") == "trajectory":
            from jepa_horizon import review

            before = len(self.probes)
            continuation = self.pending
            selected = self.primary(h, row, prev, index)
            if (
                len(self.probes) > before
                and self.probes[-1] is not continuation
                and self.pending is None
            ):
                return review(self, h, self.probes[-1])
            return selected
        return self.primary(h, row, prev, index)

    def primary(self, h, row, prev, index):
        cfg = self.policy.cfg
        base = row["base"]
        if self.pending is not None and "relay" in self.pending:
            # The host invokes us only on our own prompts. Count exactly
            # those observations, allowing for opponent choices in between.
            path = self.pending["relay"]
            key = (fingerprint(row), base, row["ask"])
            if row["turn"] != self.pending["turn"] or key != path[0]:
                self.pending = None
                self.cost["discarded"] += 1
            else:
                path.pop(0)
                if path:
                    self.cost["relay_wait"] += 1
                    return base
                self.pending["index"] = index
        if self.pending is not None or self.formation:
            if self.formation:
                line = self.formation.popleft()
            else:
                line, self.pending = self.pending, None
            if (
                line["index"] == index
                and line["observation"] == fingerprint(row)
                and line["choices"][0] == base
                and line["ask"] == row["ask"]
            ):
                self.probes.append(line)
                self.cost["combined"] += 1
                self.cost["overrides"] += int(line["chosen"] != base)
                return line["chosen"]
            self.formation.clear()
            self.cost["discarded"] += 1
        if (
            self.done()
            or row["turn"] < cfg["first"]
            or row["turn"] == self.exhausted_turn
        ):
            return base
        if row["turn"] <= self.follow_through:
            # The deeper branch used v115 after the first action. Preserve
            # that policy through the boundary that justified the change.
            self.cost["following"] += 1
            return base
        if cfg["asks"] and row["ask"] not in cfg["asks"]:
            return base
        distribution = cfg.get("profile") == "distribution"
        sequence = cfg.get("profile") == "sequence"
        initiative = cfg.get("profile") == "initiative"
        counterplay = cfg.get("profile") == "counterplay"
        guided = (
            distribution
            or sequence
            or initiative
            or counterplay
            or cfg.get("profile")
            in ("guide", "strategy", "reserve", "relay", "interrupt", "trajectory")
        )
        cascade = cfg.get("profile") == "cascade"
        conserve = cfg.get("profile") == "conserve"
        priority = cfg.get("profile") == "priority"
        pressure = cfg.get("profile") == "pressure"
        consensus = pressure or cfg.get("profile") == "consensus"
        durable = cfg.get("profile") == "durable"
        resources = cfg.get("profile") in ("resources", "outlook", "timing", "beam")
        recovery = (
            resources
            or durable
            or cfg.get("profile") in ("recovery", "strategy", "follow")
        )
        settle = cfg.get("profile") == "settle"
        flexible = (
            recovery
            or consensus
            or cfg.get("profile")
            in (
                "tactics",
                "tournament",
                "joint",
                "conserve",
                "priority",
                "patience",
            )
        )
        tempo = (
            settle
            or flexible
            or guided
            or cfg.get("profile") in ("tempo", "reply", "cascade")
        )
        moves = tempo_options(row, flexible) if tempo else options(row)
        if (initiative or counterplay) and row["ask"] == "Priority":
            raw = bytes.fromhex(row["x"])
            d = unpack([raw])
            c = d["cats"][0, raw[3] : raw[3] + raw[4], 8]
            if c[base] == CAST:
                # Consider using the permanent before spending mana on a spell.
                moves = [
                    i for i in sequence_options(row, moves) if i in moves or c[i] == 3
                ]
            elif c[base] == 3 and counterplay:
                moves = [i for i in tempo_options(row, True) if c[i] in (CAST, 3)]
        interrupt = False
        if (
            cfg.get("profile") in ("interrupt", "initiative")
            and self.cost["windows"] < 16
        ):
            expanded = interrupt_options(row, moves)
            interrupt = len(expanded) > len(moves)
            moves = expanded
        if sequence:
            moves = sequence_options(row, moves)
        hold = None
        if cfg.get("profile") == "patience":
            hold = hold_option(row, self.policy.texts)
            if hold is not None and hold not in moves:
                moves.append(hold)
        if not moves:
            return base
        choices = [base, *moves]
        names = [describe(row, i, self.policy.names) for i in choices]
        tag = (row["turn"], row["ask"], tuple(sorted(names)))
        activate = names[0] == "Pass" and any(
            name.startswith("ActivateAbility ") for name in names[1:]
        )
        if priority:
            # Keep the last quarter of the budget available to late
            # activations, targets, and optional triggers.
            focus = activate or row["ask"] in ("ChooseTarget", "May")
            if not focus and len(self.probes) >= cfg["budget"] * 3 // 4:
                return base
            if activate:
                d = unpack([bytes.fromhex(row["x"])])
                tag += (int(d["cats"][0, 0, 3]),)
        if flexible and row["ask"] not in (
            "Priority",
            "DeclareAttackers",
            "DeclareBlockers",
        ):
            d = unpack([bytes.fromhex(row["x"])])
            ref = d["ptrs"][0, 0, 3]
            tag += (int(d["card"][0, ref]) if ref != 255 else 0,)
        if guided or cascade:
            raw = bytes.fromhex(row["x"])
            d = unpack([raw])
            kind, c, n = d["kind"][0], d["cats"][0], d["nums"][0]
            hostile = (kind == 3) & (c[:, 0] == BATTLE) & (c[:, 2] == 2) & (n[:, 5] > 0)
            # Spend the combat budget on races and trades, not free damage.
            if row["ask"] == "DeclareAttackers" and base == 1 and not hostile.any():
                return base
            if names[0] == "Pass":
                tag += (int(c[0, 3]),)
            if cascade and row["ask"] == "ChooseCards" and len(set(names)) == 1:
                return base
        if tag in self.seen:
            return base
        self.seen.add(tag)
        if interrupt:
            self.cost["windows"] += 1
        obs = fingerprint(row)
        rng = random.Random("turn-v1:" + obs)
        probe = dict(
            index=index,
            turn=row["turn"],
            ask=row["ask"],
            observation=obs,
            choices=choices,
            names=names,
            trials=[],
            chosen=base,
        )
        if cfg.get("transformer") and cfg.get("card_mode") == "paired":
            prior = None
            if cfg.get("impact"):
                from jepa_impact import decision

                prior = decision(
                    self.policy.rater.net, self.policy.impact, row, choices, names
                )
            probe["action_prior"] = prior or dict(
                choices=choices, scores=self.policy.rater.actions(row, choices)
            )
        self.probes.append(probe)
        values = []
        horizon = cfg["horizon"]
        if tempo and (
            row["ask"] in ("DeclareAttackers", "DeclareBlockers")
            or names[0].startswith("PlayLand ")
        ):
            horizon = max(1, horizon)
        if guided:
            if names[0].startswith("PlayLand ") and row["turn"] <= 6:
                horizon = max(2, horizon)
            elif row["ask"] == "Priority" and names[0] != "Pass":
                horizon = max(1, horizon)
            elif row["ask"] == "ChooseTarget" and row["turn"] >= 6:
                horizon = max(1, horizon)
        probe["horizon"] = horizon
        if interrupt:
            # Compare spending the ability with keeping it through the next turn.
            horizon = max(1, horizon)
            probe.update(window=True, horizon=horizon)
        margin = cfg["margin"]
        if hold is not None:
            self.cost["hold_probes"] += 1
            probe["hold"] = hold
            horizon = max(1, horizon)
        if flexible and not conserve and row["ask"] == "Priority":
            if names[0].startswith("ActivateAbility ") or any(
                name.startswith("ActivateAbility ") for name in names[1:]
            ):
                margin = max(margin, 0.047)
            if names[0].startswith("CastSpell ") and row["turn"] > 6:
                horizon = max(1, horizon)
            probe.update(horizon=horizon, margin=margin)
        if self.hand_memory is not None:
            proposal = self.policy.history.predict(self.hand_memory, row)
            probe["hand_history"] = proposal
            prior = proposal["weights"]
        else:
            prior = self.policy.belief.weights(row) if self.policy.belief else {}
        if cfg.get("profile") == "tournament":
            from jepa_tournament import play

            return play(self, h, probe, rng)
        if cfg.get("formation") and row["ask"] in (
            "DeclareAttackers",
            "DeclareBlockers",
        ):
            from jepa_combat import evaluate

            script = evaluate(h, probe, self.policy, self.seat, rng, prior, self.cost)
            if script:
                probe.update(script[0])
                self.formation.extend(script[1:])
                self.cost["overrides"] += int(probe["chosen"] != base)
            return probe["chosen"]
        if (
            cfg.get("profile") == "relay"
            and row["ask"] == "Priority"
            and row["turn"] <= 10
            and self.cost["relays"] < 6
            and proactive(row)
        ):
            self.cost["relays"] += 1
            probe["relay_search"] = True
            return self.lines(h, probe, rng, prior)
        if priority and activate:
            probe["margin"] = max(cfg["margin"], 0.04)
            return self.lines(h, probe, rng, prior)
        if cascade:
            return self.compare_depths(h, probe, rng, prior)
        if cfg.get("profile") == "joint" and row["ask"] == "Priority":
            # Include a different payment even when we play the same land.
            if names[0].startswith("PlayLand "):
                return self.lines(h, probe, rng, prior, include_base=True)
            if any(s.startswith(("CastSpell ", "ActivateAbility ")) for s in names[1:]):
                return self.lines(h, probe, rng, prior)
        if (
            not priority
            and cfg.get("width")
            and (
                row["ask"] in ("DeclareAttackers", "DeclareBlockers")
                or (row["ask"] == "Priority" and not names[0].startswith("PlayLand "))
            )
        ):
            return self.lines(h, probe, rng, prior)
        for _ in range(4):
            salt = rng.getrandbits(56)
            if cfg["legacy"]:
                states = legacy_forecast(h, row, salt, choices, horizon)
            else:
                command = self.sample if cfg.get("condition") else "forecast"
                weights = {} if conserve and not values else prior
                states = h.ask(command, salt, choices, horizon, weights)
            if isinstance(states, dict):
                err = states["error"]
                probe["trials"].append(dict(salt=salt, error=err))
                self.cost[err] += 1
                if err == "long priority window":
                    self.exhausted_turn = row["turn"]
                    break
                if err in UNSAMPLEABLE:
                    break
                continue
            if len(states) != len(choices):
                raise ValueError("lost forecast")
            if (
                cfg.get("value") == "imminent"
                and not values
                and self.cost["alerts"] < 10
                and any("winner" not in s for s in states)
            ):
                from jepa_rollforward import imminent

                risk = self.policy.alert.hazards(states, self.seat)
                if imminent(risk):
                    self.cost["alerts"] += 1
                    future = h.ask("opposed", salt, choices, horizon + 2, weights)
                    if isinstance(future, dict):
                        self.cost["alert_errors"] += 1
                    else:
                        if len(future) != len(choices):
                            raise ValueError("missing longer forecast")
                        probe["alert"] = dict(
                            salt=salt, horizon=horizon, risk=risk.tolist()
                        )
                        horizon += 2
                        probe["horizon"] = horizon
                        states = future
                        self.cost["paired"] += 1
            v = self.policy.rater.values(states, self.seat)
            if "action_prior" in probe:
                from jepa_card_player import adjust

                v = adjust(v, states, probe["action_prior"]["scores"])
            trial = dict(
                salt=salt,
                values=v.tolist(),
                turns=[s["turn"] for s in states],
                terminal=["winner" in s for s in states],
            )
            if cfg.get("value") in ("temporal", "temporal-far") and horizon == 0:
                from jepa_temporal import score

                v = score(self, h, probe, trial)
            values.append(v)
            probe["trials"].append(trial)
            self.cost["paired"] += 1
            if pressure:
                # Recompute against the original margin, including any
                # activation surcharge, as more samples become available.
                default = probe.setdefault("default_margin", margin)
                margin = pressure_margin(values, default)
                probe["margin"] = margin
            if len(values) == 1 and v.max() - v[0] < margin / (4 if initiative else 2):
                if recovery or settle or counterplay:
                    return self.extend(h, probe, rng, prior, values, states)
                break
            if len(values) >= 2:
                j = (
                    distribution_choice(values, margin)
                    if distribution
                    else choose(values, margin, cfg.get("minimum", -0.01))
                )
                if initiative:
                    j = initiative_choice(values, margin, names)
                if j is None:
                    self.cost["resampled"] += 1
                    continue
                if hold is not None and j and choices[j] == hold:
                    # Check whether delaying the spell holds up through
                    # the next two turns on a fresh pair of draws.
                    later = self.reply_check(h, probe, j, rng, prior, 2)
                    if later is None or later < -0.005:
                        j = 0
                    else:
                        self.cost["held"] += 1
                if (recovery or settle or counterplay) and not j:
                    return self.extend(h, probe, rng, prior, values, states)
                review = (durable and row["ask"] == "Priority") or (
                    resources and j and needs_review(probe, j)
                )
                if review and j:
                    if not self.sustained(h, probe, j, rng, prior, values, margin):
                        self.cost["reversals"] += 1
                        return base
                if (
                    consensus
                    and j
                    and (
                        pressure
                        or row["ask"]
                        in ("Priority", "DeclareAttackers", "DeclareBlockers")
                    )
                    and min(v[j] - v[0] for v in values) < margin / 2
                ):
                    extra = self.reply_check(
                        h,
                        probe,
                        j,
                        rng,
                        prior,
                        max(1, horizon) if pressure else horizon,
                        "tie_break",
                    )
                    if extra is None or extra < margin / 2:
                        j = 0
                if conserve and j and row["ask"] == "Priority":
                    sacrifice = resource_risk([states[0], states[j]], self.seat)
                    uncertain = min(v[j] - v[0] for v in values) < margin / 2
                    if sacrifice or uncertain or (horizon == 0 and names[j] != "Pass"):
                        depth = 2 if sacrifice or horizon == 1 else 1
                        reply = self.reply_check(h, probe, j, rng, prior, depth)
                        if (sacrifice and (reply is None or reply < margin)) or (
                            reply is not None and reply < -0.02
                        ):
                            j = 0
                if (
                    flexible
                    and not conserve
                    and not review
                    and j
                    and len(values) == 2
                    and horizon == 0
                    and row["ask"] == "Priority"
                ):
                    # A speculative exchange of resources can be reversed
                    # immediately. Check one sampled reply before committing.
                    target = self.reply_check(h, probe, j, rng, prior)
                    if target is not None and target < -0.025:
                        j = 0
                probe["chosen"] = choices[j]
                self.cost["overrides"] += int(j != 0)
                return choices[j]
        return base

    def sustained(self, host, probe, rival, rng, prior, values, margin):
        """Check the effect after each player has had a full turn to react."""
        short = [v[rival] - v[0] for v in values]
        check = dict(choices=[probe["choices"][i] for i in (0, rival)], trials=[])
        probe["review"] = check
        # Let a larger short-term advantage survive a neutral continuation.
        # A second sample settles reversals and one-sided evidence.
        deltas = []
        for depth in (2, 3, 2):
            salt = rng.getrandbits(56)
            states = host.ask(self.sample, salt, check["choices"], depth, prior)
            trial = dict(salt=salt, horizon=depth)
            check["trials"].append(trial)
            if isinstance(states, dict):
                trial["error"] = states["error"]
                if trial["error"] in UNSAMPLEABLE:
                    break
                continue
            scores = self.policy.rater.values(states, self.seat)
            if len(scores) != 2 or not np.isfinite(scores).all():
                raise ValueError("invalid review")
            trial["values"] = scores.tolist()
            deltas.append(float(scores[1] - scores[0]))
            self.cost["paired"] += 1
            if len(deltas) == 2 or (
                deltas[0] >= margin / 2 and min(short) >= margin / 2
            ):
                break
        if not deltas:
            return min(short) >= margin / 2
        if min(short) < margin / 2 and max(deltas) < margin / 2:
            return False
        return bool(
            np.mean(deltas) >= -0.01
            and 0.4 * np.mean(short) + 0.6 * np.mean(deltas) >= 0.5 * margin
        )

    def extend(self, host, probe, rng, prior, values, states):
        """Spend extra work on close positions where one more turn may matter."""
        base = probe["choices"][0]
        if "alert" in probe:
            return base
        short = np.mean(values, axis=0)
        counterplay = self.policy.cfg.get("profile") == "counterplay"
        follow = counterplay or self.policy.cfg.get("profile") in ("follow", "settle")
        resources = self.policy.cfg.get("profile") in (
            "resources",
            "outlook",
            "timing",
            "beam",
        )
        broad = follow or resources or self.policy.cfg.get("profile") == "durable"
        if (
            short[0] > (0.72 if broad else 0.58)
            or self.cost["extended"] >= (12 if broad else 6)
            or "winner" in states[0]
            and short[0] > 0
        ):
            return base
        # Each world will be sampled again at the longer depth. Ignore
        # paths already indistinguishable in the acting seat's projection.
        eligible = opportunities(probe) if counterplay else range(1, len(short))
        picks = [
            i
            for i in eligible
            if short[i] >= short[0] - (0.035 if short[0] < 0.35 else 0.012)
            and "winner" not in states[i]
            and states[i].get("x") != states[0].get("x")
        ]
        if not picks:
            return base
        rival = max(picks, key=lambda i: short[i])
        choices = [base, probe["choices"][rival]]
        depth = 3 if short[0] < 0.35 else 2
        self.cost["extended"] += 1
        long = []
        record = dict(horizon=depth, choices=choices, trials=[])
        probe["extended"] = record
        for _ in range(3):
            salt = rng.getrandbits(56)
            future = host.ask(self.sample, salt, choices, depth, prior)
            if isinstance(future, dict):
                record["trials"].append(dict(salt=salt, error=future["error"]))
                if future["error"] in UNSAMPLEABLE:
                    break
                continue
            if len(future) != 2:
                raise ValueError("missing long forecast")
            scores = self.policy.rater.values(future, self.seat)
            record["trials"].append(
                dict(
                    salt=salt,
                    values=scores.tolist(),
                    turns=[s["turn"] for s in future],
                    terminal=["winner" in s for s in future],
                )
            )
            long.append(scores)
            self.cost["paired"] += 1
            if scores[1] <= scores[0] + 0.005:
                break
            if len(long) == 2:
                if choose(
                    long,
                    max(0.04, probe.get("margin", self.policy.cfg["margin"])),
                    self.policy.cfg.get("minimum", -0.01),
                ):
                    # Keep the screening step separately from the decisive
                    # paired evidence for the attribution and audit tools.
                    probe["screen"] = {
                        k: probe[k] for k in ("choices", "trials", "names", "horizon")
                    }
                    probe.update(probe.pop("extended"))
                    probe["names"] = [probe["names"][i] for i in (0, rival)]
                    probe["chosen"] = choices[1]
                    self.cost["overrides"] += 1
                    self.cost["recoveries"] += 1
                    # A land drop can make a new activation available
                    # immediately. Let the player search that new menu.
                    if follow or (
                        resources and not probe["names"][1].startswith("PlayLand ")
                    ):
                        self.follow_through = probe["turn"] + depth
                        probe["follow_through"] = self.follow_through
                    return choices[1]
                break
        return base

    def reply_check(self, host, probe, i, rng, prior, depth=1, key="reply"):
        salt = rng.getrandbits(56)
        choices = [probe["choices"][j] for j in (0, i)]
        states = host.ask(self.sample, salt, choices, depth, prior)
        if isinstance(states, dict):
            probe[key] = dict(
                salt=salt, choices=choices, horizon=depth, error=states["error"]
            )
            return None
        values = self.policy.rater.values(states, self.seat)
        if len(values) != 2 or not np.isfinite(values).all():
            raise ValueError("invalid paired scores")
        probe[key] = dict(
            salt=salt, choices=choices, values=values.tolist(), horizon=depth
        )
        self.cost["replies" if key == "reply" else key] += 1
        return float(values[1] - values[0])

    def compare_depths(self, host, probe, rng, prior):
        cfg = self.policy.cfg
        choices = probe["choices"]
        names = probe["names"]
        base = choices[0]
        combat = probe["ask"] in ("DeclareAttackers", "DeclareBlockers")
        land = names[0].startswith("PlayLand ")
        spell = names[0].startswith("CastSpell ")
        tactical = probe["ask"] in ("ChooseTarget", "May", "ChooseModes", "ChooseCards")
        short = 1 if combat or land else 0
        long = 2 if land or (spell and probe["turn"] <= 7) else 1
        if tactical:
            long = 0
        probe["horizon"] = [short, long]
        first = None
        margin = cfg["margin"]
        for _ in range(4):
            salt = rng.getrandbits(56)
            depth = short if first is None else long
            states = host.ask(self.sample, salt, choices, depth, prior)
            if isinstance(states, dict):
                err = states["error"]
                self.cost[err] += 1
                probe["trials"].append(dict(salt=salt, horizon=depth, error=err))
                if err in UNSAMPLEABLE or err == "long priority window":
                    break
                continue
            if len(states) != len(choices):
                raise ValueError("missing forecast")
            values = self.policy.rater.values(states, self.seat)
            self.cost["paired"] += 1
            probe["trials"].append(
                dict(
                    salt=salt,
                    horizon=depth,
                    values=values.tolist(),
                    terminal=["winner" in state for state in states],
                )
            )
            if first is None:
                first = values
                # Land choices often have zero payoff until the next turn.
                if not land and first.max() - first[0] < 0.4 * margin:
                    break
                if land and len({s.get("x") for s in states}) == 1:
                    break
                continue
            i = (
                cascade_choice(first, values, margin)
                if long != short
                else choose([first, values], margin)
            )
            self.cost["overrides"] += int(i != 0)
            probe["chosen"] = choices[i]
            return choices[i]
        return base

    def lines(self, host, probe, rng, prior=None, include_base=False):
        """Evaluate the same two decisions across at least two sampled games."""
        cfg = self.policy.cfg
        choices = probe["choices"]
        horizon = probe["horizon"]
        trials = []
        follow = {}
        relay = probe.get("relay_search", False)
        for _ in range(4):
            salt = rng.getrandbits(56)
            args = (salt, choices, horizon, prior or {}, cfg["width"])
            arms = (
                host.ask("relay", *args)
                if relay
                else host.ask(
                    "lines",
                    *args,
                    include_base,
                    *(
                        [True]
                        if cfg.get("value") in (*ROUND_MODELS, *VIEW_MODELS)
                        else []
                    )
                )
            )
            if isinstance(arms, dict):
                err = arms["error"]
                probe["trials"].append(dict(salt=salt, error=err))
                self.cost[err] += 1
                if err == "long priority window":
                    self.exhausted_turn = probe["turn"]
                    break
                if err in UNSAMPLEABLE:
                    break
                continue
            if len(arms) != len(choices):
                raise ValueError("missing line")
            states = [s for arm in arms for s in arm["states"]]
            rated = self.policy.rater.values(states, self.seat)
            if "action_prior" in probe:
                from jepa_card_player import adjust

                indices = [i for i, arm in enumerate(arms) for _ in arm["states"]]
                rated = adjust(rated, states, probe["action_prior"]["scores"], indices)
            values = iter(rated.tolist())
            scores = {}
            direct = []
            for j, arm in enumerate(arms):
                if len(arm["states"]) != len(arm["picks"]) + 1:
                    raise ValueError("misaligned branches")
                scores[(j, None)] = next(values)
                direct.append(scores[(j, None)])
                if not arm["picks"]:
                    continue
                path = arm["path"] if relay else [arm["next"]]
                if not 1 <= len(path) <= 6 or any(
                    r["actor"] != self.seat or r["turn"] != probe["turn"] for r in path
                ):
                    raise ValueError("invalid continuation")
                row = path[-1]
                trace = tuple((fingerprint(r), r["base"], r["ask"]) for r in path)
                for second in arm["picks"]:
                    if relay and (
                        second == row["base"]
                        or not 0 <= second < bytes.fromhex(row["x"])[4]
                    ):
                        raise ValueError("illegal relay continuation")
                    key = (j, (trace, second))
                    follow[key] = row
                    scores[key] = next(values)
                    self.cost["extensions"] += 1
            self.cost["paired"] += 1
            record = dict(salt=salt, values=direct)
            probe["trials"].append(record)
            trials.append((record, scores))
            if len(trials) == 1:
                if max(scores.values()) - direct[0] < cfg["margin"] / (
                    4 if cfg.get("profile") == "initiative" else 2
                ):
                    if (
                        cfg.get("profile") in ("strategy", "settle", "counterplay")
                        and horizon < 2
                    ):
                        return self.extend(
                            host,
                            probe,
                            rng,
                            prior or {},
                            [direct],
                            [arm["states"][0] for arm in arms],
                        )
                    break
                continue
            # Require the same follow-up observation and choice in both
            # branches. Single moves are always included.
            common = [key for key in scores if all(key in s for _, s in trials)]
            joint = [[s[k] for k in common] for _, s in trials]
            margin = probe.get("margin", cfg["margin"])
            best = (
                distribution_choice(joint, margin)
                if cfg.get("profile") == "distribution"
                else choose(joint, margin, cfg.get("minimum", -0.01))
            )
            if cfg.get("profile") == "initiative":
                best = initiative_choice(
                    joint, margin, [probe["names"][index] for index, _ in common]
                )
            if best is None:
                self.cost["resampled"] += 1
                continue
            key = common[best]
            if (
                not best
                and cfg.get("profile") in ("strategy", "settle", "counterplay")
                and horizon < 2
            ):
                return self.extend(
                    host,
                    probe,
                    rng,
                    prior or {},
                    [r["values"] for r, _ in trials],
                    [arm["states"][0] for arm in arms],
                )
            j, second = key
            if second is not None:
                row = follow[key]
                trace, pick = second
                obs, base, _ = trace[-1]
                self.pending = dict(
                    index=probe["index"] + 1,
                    turn=row["turn"],
                    ask=row["ask"],
                    observation=obs,
                    choices=[base, pick],
                    chosen=pick,
                    horizon=horizon,
                    names=[describe(row, i, self.policy.names) for i in (base, pick)],
                    trials=[
                        dict(salt=r["salt"], values=[s[(j, None)], s[key]])
                        for r, s in trials
                    ],
                )
                for r, s in trials:
                    r["direct"] = r["values"][j]
                    r["values"][j] = s[key]
                probe["follow"] = obs
                if relay:
                    probe["relay_path"] = trace
                    self.pending["relay"] = list(trace)
                    self.pending["origin"] = probe["index"]
            self.cost["overrides"] += int(j != 0)
            probe["chosen"] = choices[j]
            return choices[j]
        return choices[0]
