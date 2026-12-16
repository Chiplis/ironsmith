"""Dense same-turn comparison heads for visible gameplay. No outcome or seed at inference."""

import numpy as np
from jepa_memory import Memory, visible_row, observation, forward, ARMS
from jepa_frontier import check, load, digest
from jepa_memory_kernel import features, RULES


def context(h, k, rule):
    check(
        rule in RULES and len(k) == len(h) and np.isin(k, [0, 1, 2, 3]).all(),
        "bad memory",
    )
    if rule == "current":
        return np.zeros((len(h), 0), float)
    if rule == "kind":
        return np.eye(4)[k, 1:]
    return h


def compress(bank, head):
    x, h, k = bank
    c = context(h, k, head["rule"])
    alpha = np.asarray(head["alpha"])
    check(alpha.shape == (len(x),) and np.isfinite(alpha).all(), "broken basis")
    # Sum support-vector contributions once. The player needs no training
    # menus or labels, just a linear term and the two-way interaction.
    w = x.T * alpha
    return np.column_stack((w.sum(1), w @ c)), float(head["bias"])


def predict(x, ctx, weight, bias):
    check(
        x.ndim == ctx.ndim == 2
        and len(x) == len(ctx)
        and weight.shape == (x.shape[1], 1 + ctx.shape[1]),
        "wrong shape",
    )
    y = bias + x @ weight[:, 0] + np.sum((x @ weight[:, 1:]) * ctx, axis=1)
    check(np.isfinite(y).all(), "invalid direction scores")
    return y


def export(a, out):
    src = a / "memory-study"
    heads = load(src / "heads/settings.json")
    check(
        heads["basis"] == digest(src / "basis.npz")
        and heads["plan"] == digest(src / "settings.json"),
        "changed basis",
    )
    d = {"source": np.array(digest(src / "heads/settings.json"))}
    with np.load(src / "basis.npz", allow_pickle=False) as z:
        for arm in ARMS:
            bank = tuple(z[arm + "_" + k] for k in ("x", "h", "k"))
            for rule in RULES:
                key = arm + "_" + rule
                d[key], d[key + "_bias"] = compress(bank, heads["models"][key])
    if out.exists():
        with np.load(out, allow_pickle=False) as existing:
            check(
                set(existing) == set(d)
                and all(np.array_equal(existing[k], v) for k, v in d.items()),
                "changed player weights",
            )
    else:
        with out.with_suffix(".tmp").open("wb") as f:
            np.savez(f, **d)
        out.with_suffix(".tmp").replace(out)


class Adviser:
    """Score alternatives, then record only the action actually taken."""

    def __init__(self, seat, models, weights):
        self.past = Memory(seat)
        self.seat = seat
        self.models = models
        check(bool(models) and set(models) <= set(ARMS), "unknown transformer")
        self.heads = {}
        with np.load(weights, allow_pickle=False) as z:
            for arm in models:
                for rule in RULES:
                    name = arm + "_" + rule
                    self.heads[name] = (z[name], float(z[name + "_bias"]))

    def remember(self, row, played):
        self.past.remember(row, played)

    def logits(self, row, alternatives):
        r = visible_row(row)
        raw = observation(r, self.seat)[0]
        check(
            row.get("node", 0) == 0
            and len(alternatives) > 0
            and len(set(alternatives)) == len(alternatives)
            and all(
                type(i) is int and 0 <= i < raw[4] and i != r["base"]
                for i in alternatives
            ),
            "expected distinct live alternatives",
        )
        prior = self.past.before(r)
        tasks = [(raw, self.seat, raw[3] + r["base"], raw[3] + i) for i in alternatives]
        if prior:
            tasks.append(prior[:4])
        kind = np.full(len(alternatives), prior[4] if prior else 0, dtype=int)
        result = {}
        for arm, net in self.models.items():
            out = forward(net, tasks)
            vectors = features(out["delta"][:, 1:])
            x = vectors[: len(alternatives)]
            h = np.broadcast_to(vectors[-1], x.shape) if prior else np.zeros_like(x)
            for rule in RULES:
                name = arm + "_" + rule
                result[name] = predict(x, context(h, kind, rule), *self.heads[name])
        return result

    def resolve(self, row, alternative, five, adaptive, head="jepa_memory"):
        """Break only a disagreement of the two search rules, respecting consensus."""
        check(
            type(five) is bool and type(adaptive) is bool and head in self.heads,
            "bad votes",
        )
        r = visible_row(row)
        raw = observation(r, self.seat)[0]
        check(
            row.get("node", 0) == 0
            and type(alternative) is int
            and 0 <= alternative < raw[4]
            and alternative != r["base"],
            "bad option",
        )
        yes = five if five == adaptive else self.logits(row, [alternative])[head][0] > 0
        return alternative if yes else r["base"]
