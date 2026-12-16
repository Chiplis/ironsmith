"""Spend five turns on unresolved primary menus and a turn on omitted actions."""

from collections import Counter
import numpy as np
from jepa_path_player import Pilot, DEPTH, encode, forecast, pick, verify as verify_main
from jepa_path_screen import continue_menu
from jepa_screen_native import resume
from jepa_advantage import describe
from jepa_windows import candidates, salts, LIMIT, WIDTH
from jepa_worlds import fingerprint

POLICY = "static-5"


def first(trace):
    return dict(
        x=[v[:1] for v in trace["x"]],
        end=[v[:1] for v in trace["end"]],
        stopped="paused",
    )


def tied(trace):
    x = np.asarray(trace["x"], float)[None]
    t = np.asarray(trace["end"])[None]
    return not continue_menu(x, t, "tied")[0]


def reuse(control):
    """Development only. Export sampled traces, with no deal seed or actual outcomes."""
    cache = {}
    prefix = []
    for p in control["probes"]:
        new = True
        for t in p["trials"]:
            key = (
                tuple(prefix),
                p["index"],
                p["observation"],
                t["salt"],
                tuple(p["choices"]),
            )
            if key in cache:
                raise ValueError("repeated control sample")
            if "error" in t:
                trace = dict(error=t["error"])
            else:
                trace = t["trace"]
                if new and tied(first(trace)):
                    trace = first(trace)
                new = False
            cache[key] = trace
        if p["chosen"] != p["choices"][0]:
            prefix.append((p["index"], p["chosen"]))
    return cache


class Screen:
    """A paused native branch lives only until the next request."""

    def __init__(self, host, pilot, turn):
        self.host, self.pilot, self.turn = host, pilot, turn

    def pause(self):
        return self.host.pause()

    def ask(self, cmd, salt, choices, depth, prior):
        if cmd != "paths" or depth != DEPTH or prior:
            raise ValueError("unexpected request")
        p = self.pilot
        if any("values" in t for t in p.probes[-1]["trials"]):
            return self.host.ask(cmd, salt, choices, depth, prior)
        reply = self.host.ask("path_begin", salt, choices, depth, prior)
        if "error" in reply:
            return reply
        near = encode(p.search.encoder, reply, self.turn, p.seat, len(choices))
        if len(reply["boundaries"]) != 1 or reply["stopped"] != "paused":
            raise ValueError("wrong screening horizon")
        if tied(near):
            return reply
        return resume(self.host, salt, reply)


class Wide:
    def __init__(self, search, seat, cache=None):
        self.main = Pilot(search, seat, POLICY, {} if cache is None else cache)
        self.extra = {}
        self.seen = set()
        self.work = Counter()

    def done(self):
        return self.main.done()

    @property
    def probes(self):
        table = {p["index"]: p for p in self.main.probes}
        for j, w in self.extra.items():
            table[j] = dict(w, primary=table[j]) if j in table else w
        return [table[j] for j in sorted(table)]

    @property
    def cost(self):
        return self.main.cost + self.work

    def decide(self, host, row, prev, index):
        p = self.main
        action = p.decide(Screen(host, p, row["turn"]), row, prev, index)
        if (
            action != row["base"]
            or self.done()
            or len(self.extra) >= LIMIT
            or p.skipped == row["turn"]
        ):
            return action
        role, options = candidates(row)
        tag = row["turn"], role
        if not options or tag in self.seen:
            return action
        self.seen.add(tag)
        choices = [action, *options]
        obs = fingerprint(row)
        trials = []
        w = dict(
            index=index,
            turn=row["turn"],
            ask=row["ask"],
            observation=obs,
            choices=choices,
            names=[describe(row, j, p.search.names) for j in choices],
            wider=role,
            trials=trials,
        )
        self.extra[index] = w
        self.work["additional"] += 1
        for salt in salts(obs):
            r = host.ask("paths", salt, choices, 1, {})
            if "error" in r:
                trials.append(dict(error=r["error"], salt=salt))
                self.work["extra_errors"] += 1
            else:
                if r["stopped"] is not None or len(r["boundaries"]) != 1:
                    raise ValueError("invalid one-turn search")
                trace = encode(
                    p.search.encoder,
                    dict(r, stopped="one"),
                    row["turn"],
                    p.seat,
                    len(choices),
                )
                values = forecast(trace, len(choices), POLICY, p.search.weights)
                trials.append(dict(salt=salt, trace=trace, values=values.tolist()))
                self.work["extra_pairs"] += 1
            answer = pick(trials, choices)
            if answer is not None:
                w["chosen"] = answer
                if answer != action:
                    p.changed.append((index, answer))
                    self.work["extra_overrides"] += 1
                    self.work["overrides"] += 1
                return answer
        raise ValueError("unterminated decision")


def verify_extra(w, weights):
    choices = w["choices"]
    if (
        w["ask"] != "Priority"
        or w["wider"] not in ("pass", "cast", "land")
        or not 2 <= len(choices) <= WIDTH + 1
        or len(set(choices)) != len(choices)
        or len(w["names"]) != len(choices)
        or not 1 <= len(w["trials"]) <= 4
    ):
        raise ValueError("invalid additional menu")
    if "primary" in w:
        p = w["primary"]
        if (
            any(w[k] != p[k] for k in ("observation", "index", "turn", "ask"))
            or p["chosen"] != p["choices"][0]
            or p["chosen"] != choices[0]
            or set(p["choices"][1:]) & set(choices[1:])
        ):
            raise ValueError("additional action replaced an accepted choice")
    trials = []
    work = Counter(additional=1)
    for salt, t in zip(salts(w["observation"]), w["trials"]):
        if salt != t["salt"] or pick(trials, choices) is not None:
            raise ValueError("unexpected extra sample")
        if "error" in t:
            if set(t) != {"error", "salt"}:
                raise ValueError("failed additional sample used")
            work["extra_errors"] += 1
        else:
            v = t["trace"]
            if v["stopped"] != "one" or len(v["x"][0]) != 1:
                raise ValueError("wrong extra depth")
            expected = forecast(v, len(choices), POLICY, weights)
            if np.shape(t["values"]) != expected.shape or not np.allclose(
                expected, t["values"], rtol=0, atol=1e-10
            ):
                raise ValueError("changed scores")
            work["extra_pairs"] += 1
        trials.append(t)
    if pick(trials, choices) != w["chosen"]:
        raise ValueError("unsupported extra move")
    if choices[0] != w["chosen"]:
        work.update(["extra_overrides", "overrides"])
    return work


def verify(data, weights, cache=None):
    """Reconstruct the gate, extra choices, cache eligibility and both budgets."""
    cache = {} if cache is None else cache
    prefix = []
    regular = []
    used = set()
    work = Counter()
    hits = screened = steps = 0
    for w in data["probes"]:
        p = w.get("primary") if "wider" in w else w
        if p:
            regular.append(p)
            new = True
            for t in p["trials"]:
                key = (
                    tuple(prefix),
                    p["index"],
                    p["observation"],
                    t["salt"],
                    tuple(p["choices"]),
                )
                record = dict(error=t["error"]) if "error" in t else t["trace"]
                if key in cache:
                    hits += 1
                    if record != cache[key]:
                        raise ValueError("unmatched cached paths")
                if "error" in t:
                    continue
                test = new and tied(first(record))
                if test != (record["stopped"] == "paused") or (
                    test and len(record["x"][0]) != 1
                ):
                    raise ValueError("incorrect early exit")
                new = False
                screened += int(test)
                steps += len(record["x"]) + int(
                    (~np.asarray(record["end"])[:, :-1]).sum()
                )
        if "wider" in w:
            tag = w["turn"], w["wider"]
            if tag in used or len(used) >= LIMIT:
                raise ValueError("repeated additional window")
            used.add(tag)
            extra = verify_extra(w, weights)
            work.update(extra)
            steps += extra["extra_pairs"] * len(w["choices"])
        if w["chosen"] != w["choices"][0]:
            prefix.append((w["index"], w["chosen"]))
    cost = Counter(data["cost"])
    cost.subtract(work)
    if cost.get("hits", 0) != hits or any(n < 0 for n in cost.values()):
        raise ValueError("wrong cache or additional counts")
    main = verify_main(dict(probes=regular, cost=+cost), POLICY, weights)
    totals = main + work
    totals["truncated"] -= screened
    totals.update(hits=hits, screened=screened, boundaries=steps)
    return totals
