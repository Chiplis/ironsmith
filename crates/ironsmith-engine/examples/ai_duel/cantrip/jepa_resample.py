"""Evaluate frozen decision rules on the same hidden samples without showing the label."""

from collections import Counter
import numpy as np

from jepa_extension_player import rate, sample, POLICY as SELECTIVE, next_step
from jepa_frontier import check
from jepa_path_player import encode, forecast, pick, sample_rng, MARGIN, FLOOR
from jepa_triage_player import routed
from jepa_worlds import fingerprint

FIVE = "static-5"
METHODS = (FIVE, SELECTIVE)


class JointPath:
    """Expose exactly the replies that the selective actor would have received.
    Also capture the five-turn prefix for a separate estimate if needed.
    """

    def __init__(self, host, need_five):
        self.host, self.both = host, need_five
        self.layers = []
        self.stop = None
        self.work = None
        self.five = None
        self.salt = None

    def record(self, reply):
        check(
            "error" not in reply and self.stop in (None, "paused"), "missing checkpoint"
        )
        self.layers.extend(reply["boundaries"])
        self.stop = reply["stopped"]
        self.work = reply["work"]
        if (
            self.both
            and self.five is None
            and (len(self.layers) == 5 or self.stop != "paused")
        ):
            check(len(self.layers) <= 5, "missed fixed prefix")
            self.five = dict(
                boundaries=self.layers.copy(),
                stopped=None if len(self.layers) == 5 else self.stop,
                work=self.work,
            )
        return reply

    def ask(self, cmd, salt, *args):
        if cmd == "path_begin":
            check(self.salt is None and args[1] == 9, "wrong start")
            self.salt = salt
            first = self.host.ask(cmd, salt, *args)
            if "error" in first:
                self.stop = "failed"
                return first
            return self.record(first)
        check(self.salt == salt and self.stop == "paused", "unexpected continuation")
        if cmd == "path_until":
            check(args == (3,), "unexpected stop")
            return self.record(self.host.ask(cmd, salt, *args))
        check(cmd == "path_finish" and not args, "wrong final call")
        if not self.both:
            return self.record(self.host.ask(cmd, salt))
        mid = self.record(self.host.ask("path_until", salt, 5))
        if self.stop != "paused":
            return mid
        last = self.record(self.host.ask(cmd, salt))
        return dict(last, boundaries=mid["boundaries"] + last["boundaries"])

    def fixed(self):
        check(self.both and self.stop != "failed", "no fixed arm")
        if self.five is None:
            check(self.stop == "paused" and len(self.layers) < 5, "invalid early stop")
            self.record(self.host.ask("path_until", self.salt, 5))
        check(self.five is not None, "missing fifth boundary")
        return self.five


def assess(which, t, plan):
    if which == SELECTIVE:
        return rate(t, 2, SELECTIVE, plan["controller"])
    check(which == FIVE, "wrong player")
    w = np.asarray(t["work"])
    check(
        w.shape == (1, 2)
        and np.issubdtype(w.dtype, np.integer)
        and w.min() >= 0
        and (w.max() <= 160 or t["stopped"] == "rollout work limit")
        and t["stopped"] != "paused",
        "bad fixed work",
    )
    return forecast(t, 2, FIVE, plan["fixed"])


def draw(host, encoder, seat, turn, choices, salt, plan, need):
    # Neither the sampled move's original result nor a prior from the deal is supplied.
    runner = JointPath(host, FIVE in need)
    traces = {}
    if SELECTIVE in need:
        tr = sample(runner, encoder, seat, turn, choices, salt, plan["controller"])
        if "error" in tr:
            return dict(salt=salt, error=tr["error"])
        traces[SELECTIVE] = tr
    else:
        check(need == [FIVE], "empty arm")
        first = runner.ask("path_begin", salt, choices, 9, {})
        if "error" in first:
            return dict(salt=salt, error=first["error"])
    if FIVE in need:
        reply = runner.fixed()
        fixed = encode(encoder, reply, turn, seat, 2)
        fixed["work"] = [reply["work"]]
        traces[FIVE] = fixed
    return dict(salt=salt, traces=traces)


def screen(first, plan):
    return (
        next_step(
            dict(x=[v[:1] for v in first["x"]], end=[e[:1] for e in first["end"]]),
            routed(plan, True),
        )
        > 1
    )


def compare(choices, obs, plan, source):
    """Track separate stop decisions, including one arm asking for a second draw alone."""
    check(len(choices) == 2 and choices[0] != choices[1], "need a single alternative")
    rng = sample_rng(obs)
    trials = {k: [] for k in METHODS}
    samples = []
    errors = Counter()
    for _ in range(4):
        need = [k for k in METHODS if pick(trials[k], choices) is None]
        if not need:
            break
        salt = rng.getrandbits(56)
        event = source(salt, need)
        check(
            event["salt"] == salt and all(e["salt"] != salt for e in samples),
            "wrong draw",
        )
        samples.append(event)
        if "error" in event:
            check(set(event) == {"error", "salt"}, "scored rejected sample")
            errors[event["error"]] += 1
            for k in need:
                trials[k].append(event)
        else:
            pair = event["traces"]
            check(set(pair) == set(need), "unexpected or missing trial")
            if len(pair) == 2:
                a, b = pair[FIVE], pair[SELECTIVE]
                n = min(len(a["x"][0]), len(b["x"][0]))
                check(
                    np.allclose(
                        np.array(a["x"])[:, :n],
                        np.array(b["x"])[:, :n],
                        atol=1e-6,
                        rtol=0,
                    )
                    and np.array_equal(
                        np.array(a["end"])[:, :n], np.array(b["end"])[:, :n]
                    ),
                    "different common observations",
                )
            for k in need:
                t = pair[k]
                v = assess(k, t, plan)
                check(v.shape == (2,) and np.isfinite(v).all(), "malformed values")
                trials[k].append(dict(values=v.tolist(), trace=t))
    result = {}
    for arm, r in trials.items():
        yes = pick(r, choices)
        check(yes in choices, "missing stopping rule")
        valid = [obs for obs in r if "trace" in obs]
        gap = [p["values"][1] - p["values"][0] for p in valid]
        if len(valid) == 2:
            expected = min(gap) >= FLOOR and sum(gap) / 2 >= MARGIN
            status = "change" if expected else "decline"
        elif not valid:
            expected = False
            status = "unavailable"
        else:
            expected = False
            status = "weak" if gap[0] < MARGIN / 2 else "insufficient"
        check((yes != choices[0]) == expected, "different decision")
        result[arm] = dict(
            status=status,
            gaps=gap,
            attempts=len(r),
            truncated=sum(bool(p["trace"]["stopped"]) for p in valid),
        )
        if arm == SELECTIVE:
            result[arm]["advance"] = screen(valid[0]["trace"], plan) if valid else False
    return dict(
        observation=obs,
        choices=choices,
        samples=samples,
        arms=result,
        errors=dict(errors),
    )


def query(host, encoder, row, alt, plan):
    choices = [row["base"], alt]
    check(
        set(row).isdisjoint({"truth", "end", "winner", "seed", "sampled_opponent"})
        and row.get("node", 0) == 0
        and 0 <= alt < bytes.fromhex(row["x"])[4],
        "invalid root",
    )

    def fetch(salt, need):
        return draw(host, encoder, row["actor"], row["turn"], choices, salt, plan, need)

    return compare(choices, fingerprint(row), plan, fetch)


def verify(record, plan):
    events = iter(record["samples"])

    def fetch(salt, need):
        item = next(events, None)
        check(item is not None, "truncated report")
        return item

    result = compare(record["choices"], record["observation"], plan, fetch)
    check(next(events, None) is None and result == record, "tampered evidence")
    return result
