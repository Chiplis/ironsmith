"""An optional commitment to keep a named instant for a later priority window."""

from dataclasses import dataclass
from jepa_distance import public
from jepa_frontier import check
from jepa_recurrence import priority
from jepa_features import unpack


def opportunity(phase, enemy_stack, own_turn):
    return enemy_stack or phase in (6, 7) or (not own_turn and phase >= 11)


def active(r):
    n = unpack([bytes.fromhex(r["x"])])["nums"][0, 1:3]
    check(
        n[:, 18].argmax() == r["actor"] and sum(n[:, 19] > 0) == 1,
        "unavailable active seat",
    )
    return bool(n[:, 18] @ n[:, 19])


def instant(text):
    return any(
        line.startswith("Type: ") and "Instant" in line for line in text.splitlines()
    )


@dataclass(frozen=True)
class Hold:
    seat: int
    card: int
    expiry: int

    @staticmethod
    def begin(row, texts):
        r = public(row)
        choices, phase, enemy = priority(r)
        own = active(r)
        kind, card = choices[r["base"]]
        check(
            kind == "cast"
            and card
            and instant(texts[card])
            and not opportunity(phase, enemy, own),
            "wrong instant",
        )
        check(choices.count(("pass", 0)) == 1, "need one pass")
        return Hold(r["actor"], card, r["turn"] + int(own)), choices.index(("pass", 0))

    def choose(self, row):
        """Return the legal choice and memory remaining after this observation."""
        r = public(row)
        check(r["actor"] == self.seat, "opposing seat")
        if r["turn"] > self.expiry:
            return r["base"], None
        if r["ask"] != "Priority":
            return r["base"], self
        options, phase, enemy = priority(r)
        return self.select(options, r["base"], phase, enemy, active(r))

    def select(self, options, index, phase, enemy, own):
        if options[index] != ("cast", self.card):
            return index, self
        if opportunity(phase, enemy, own) or options.count(("pass", 0)) != 1:
            return index, None
        return options.index(("pass", 0)), self
