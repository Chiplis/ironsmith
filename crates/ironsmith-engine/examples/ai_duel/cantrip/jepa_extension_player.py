"""Use a learned depth decision in the conditioned multi-world pilot."""

import numpy as np
from jepa_extension import horizon, LONG, SHORT
from jepa_path_screen import continue_menu
from jepa_path_value import inputs, score, control
from jepa_path_player import encode, Pilot, verify

POLICY = "selective-9"


def next_step(trace, plan):
    x = np.asarray(trace["x"], float)[None]
    t = np.asarray(trace["end"])[None]
    if "screen" in plan:
        from jepa_triage import extend

        if not extend(x, t, plan["screen"])[0]:
            return 1
    if not continue_menu(x, t, "tied")[0]:
        return 1
    if x.shape[2] < SHORT:
        return SHORT
    return int(horizon(x, t, plan)[0])


def rate(trace, n, policy, plan):
    if policy != POLICY:
        raise ValueError("wrong policy")
    x = np.asarray(trace["x"], float)[None]
    t = np.asarray(trace["end"])[None]
    if x.ndim != 4 or x.shape[1] != n or not 1 <= x.shape[2] <= LONG:
        raise ValueError("invalid path")
    h = x.shape[2]
    inputs(x, t, h)
    stop = trace["stopped"]
    requested = next_step(trace, plan)
    if stop is None:
        if h != requested:
            raise ValueError("wrong stopping depth")
    elif h >= requested or not isinstance(stop, str) or not stop or stop == "paused":
        raise ValueError("invalid partial forecast")
    costs = trace["work"]
    checkpoints = (
        [1]
        + ([SHORT] if requested >= SHORT else [])
        + ([LONG] if requested >= LONG else [])
    )
    if len(costs) != len(checkpoints):
        raise ValueError("missing counters")
    prev = np.zeros(n)
    for i, w in enumerate(costs):
        if (
            len(w) != n
            or any(type(v) != int for v in w)
            or np.any(w < prev)
            or (max(w) > 160 and (stop != "rollout work limit" or i != len(costs) - 1))
        ):
            raise ValueError("invalid callback accounting")
        prev = np.asarray(w)
    if requested == 1:
        return np.full(n, x[0, 0, 0, 0])
    if h < SHORT:
        return control(x, t, h, "two")[0]
    return score(x, t, plan["long" if h == LONG else "short"])[0]


def sample(host, encoder, seat, turn, choices, salt, plan):
    # Work counters are only used for auditing, never to choose the horizon.
    first = host.ask("path_begin", salt, choices, LONG, {})
    if "error" in first:
        return dict(error=first["error"])
    layers = []
    work = []
    reply = first
    previous = None
    for stage in (1, SHORT, LONG):
        if stage > 1:
            reply = (
                host.ask("path_until", salt, stage)
                if stage == SHORT
                else host.ask("path_finish", salt)
            )
        if "error" in reply:
            raise ValueError("lost path checkpoint")
        layers.extend(reply["boundaries"])
        work.append(reply["work"])
        reason = reply["stopped"]
        if (
            len(layers) > stage
            or not layers
            or (len(layers) == stage and reason != ("paused" if stage < LONG else None))
            or (len(layers) < stage and reason in (None, "paused"))
        ):
            raise ValueError("unexpected checkpoint response")
        trace = encode(
            encoder,
            dict(boundaries=layers, stopped=reason),
            turn,
            seat,
            len(choices),
            limit=LONG,
        )
        # A different encoder batch size may round a score differently.
        # Preserve the exact prefix that decided to extend this sample.
        if previous is not None:
            for new, old in zip(trace["x"], previous["x"], strict=True):
                if not np.allclose(new[: len(old)], old, rtol=0, atol=1e-6):
                    raise ValueError("unstable checkpoint")
                new[: len(old)] = old
        previous = trace
        if reason != "paused" or next_step(trace, plan) == stage:
            if reason == "paused":
                trace["stopped"] = None
            trace["work"] = work
            return trace
    raise ValueError("missing final score")


class Selective(Pilot):
    rate = staticmethod(rate)

    def __init__(self, search, seat):
        super().__init__(search, seat, POLICY, {})

    def sample(self, host, salt, choices, turn):
        return sample(
            host,
            self.search.encoder,
            self.seat,
            turn,
            choices,
            salt,
            self.search.weights,
        )


def audit_trace(game, plan):
    counts = verify(game, POLICY, plan, rate=rate)
    if game["cost"].get("hits", 0):
        raise ValueError("unexpected cached simulation")
    for p in game["probes"]:
        for trial in p["trials"]:
            if "trace" not in trial:
                continue
            t = trial["trace"]
            k = next_step(t, plan)
            counts[f"requested_{k}"] += 1
            counts["callbacks"] += sum(t["work"][-1])
            live = np.asarray(t["end"])
            counts["turns"] += len(live) + int((~live[:, :-1]).sum())
    return counts


def common(left, right):
    """Check the same salt stream and corresponding simulated prefixes up to divergence."""
    shared = 0
    for a, b in zip(left["probes"], right["probes"]):
        for key in ("index", "observation", "turn", "ask", "choices", "names"):
            if a[key] != b[key]:
                raise ValueError("different menu before divergence")
        for first, second in zip(a["trials"], b["trials"]):
            if first["salt"] != second["salt"] or first.get("error") != second.get(
                "error"
            ):
                raise ValueError("changed common draw")
            if "trace" in first:
                u, v = first["trace"], second["trace"]
                depth = min(len(u["x"][0]), len(v["x"][0]))
                if not np.array_equal(
                    np.asarray(u["end"])[:, :depth], np.asarray(v["end"])[:, :depth]
                ) or not np.allclose(
                    np.asarray(u["x"])[:, :depth],
                    np.asarray(v["x"])[:, :depth],
                    rtol=0,
                    atol=1e-6,
                ):
                    raise ValueError("different simulated continuation")
                shared += 1
        if a["chosen"] != b["chosen"]:
            return shared
    if (
        len(left["probes"]) != len(right["probes"])
        or left["changes"] != right["changes"]
        or any(
            left["end"].get(q) != right["end"].get(q)
            for q in ("winner", "life", "turn", "error")
        )
    ):
        raise ValueError("different game without different action")
    return shared
