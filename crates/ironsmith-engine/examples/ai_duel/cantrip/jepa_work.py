"""Opt-in guide/resource pilot with a per-decision cap shared across all disposable forecasts."""

COMMANDS = frozenset(
    (
        "conditioned",
        "lines",
        "opposed",
        "forecast",
        "formation",
        "reserve",
        "beam",
        "endings",
        "relay",
        "paths",
    )
)
LIMIT_REPLY = {"error": "mana forecast work limit"}


class Exhausted(Exception):
    """A disposable decision ran out of mana activations."""


class Decision:
    def __init__(self, host, limit):
        if type(limit) != int or not 0 <= limit < 2**64:
            raise ValueError("invalid activation budget")
        self.host, self.left, self.calls = host, limit, []
        self.exhausted = False

    def ask(self, cmd, *args):
        if cmd not in COMMANDS:
            raise ValueError("only independent comparisons allowed")
        if self.exhausted:
            raise Exhausted()
        r = self.host.ask("measure", self.left, [cmd, *args])
        if not isinstance(r, dict) or set(r) != {"activations", "exhausted", "reply"}:
            raise ValueError("actor missing forecast accounting")
        n, over, value = r["activations"], r["exhausted"], r["reply"]
        if type(n) != int or type(over) != bool or not 0 <= n <= self.left:
            raise ValueError("invalid activation count")
        if over != (value == LIMIT_REPLY) or (over and n != self.left):
            raise ValueError("invalid exhausted comparison")
        self.left -= n
        self.calls.append(dict(command=cmd, activations=n, exhausted=over))
        if over:
            self.exhausted = True
            raise Exhausted()
        return value


class BoundedPilot:
    """Discard all evidence for an unfinished decision and fall back to the teacher."""

    def __init__(self, pilot, limit):
        cfg = pilot.policy.cfg
        if (
            cfg.get("profile") not in ("resources", "guide")
            or not cfg.get("condition")
            or any(
                cfg.get(k)
                for k in (
                    "legacy",
                    "formation",
                    "gate",
                    "intent",
                    "windows",
                    "hand_history",
                    "develop",
                    "endings",
                    "transformer",
                )
            )
        ):
            raise ValueError("expected the ordinary conditioned guide/resource pilot")
        Decision(None, limit)
        self.pilot, self.limit = pilot, limit
        self.cost, self.probes = pilot.cost, pilot.probes
        self.log = []

    def done(self):
        return self.pilot.done()

    def decide(self, host, row, prev, index):
        d = Decision(host, self.limit)
        pilot = self.pilot
        before = len(self.probes)
        old_cost = self.cost.copy()
        follow = pilot.follow_through
        try:
            move = pilot.decide(d, row, prev, index)
        except Exhausted:
            if not d.exhausted or len(self.probes) != before + 1:
                raise
            # A partial score, continuation or override must never influence the
            # game. Count this attempt against the existing prompt budget.
            pilot.pending = None
            pilot.formation.clear()
            pilot.follow_through = follow
            pilot.exhausted_turn = row["turn"]
            self.cost.clear()
            self.cost.update(old_cost)
            self.cost["mana forecast work limit"] += 1
            p = self.probes[-1]
            self.probes[-1] = {
                k: p[k]
                for k in ("index", "turn", "ask", "observation", "choices", "names")
            }
            self.probes[-1].update(trials=[], chosen=row["base"], exhausted=True)
            move = row["base"]
        if d.calls:
            self.log.append(
                dict(
                    index=index,
                    turn=row["turn"],
                    activations=self.limit - d.left,
                    exhausted=d.exhausted,
                    calls=d.calls,
                )
            )
        return move
