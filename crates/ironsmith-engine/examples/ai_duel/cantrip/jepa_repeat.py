"""Evaluate two independent votes using frozen paths. Recompute only missing draws."""

from collections import Counter
import numpy as np
from jepa_frontier import check
from jepa_stopping import choose_depth, values, STAGES
from jepa_path_value import inputs, control, score
from jepa_path_player import encode, sample_rng, FLOOR, MARGIN
from jepa_resample import FIVE, SELECTIVE
from jepa_extension_player import next_step
from jepa_worlds import UNSAMPLEABLE


def validate(t):
    x, e = np.asarray(t["x"], float)[None], np.asarray(t["end"])[None]
    check(x.ndim == 4 and x.shape[1] == 2 and 1 <= x.shape[2] <= 9, "wrong shape")
    x, e = inputs(x, e, x.shape[2])
    reason = t["stopped"]
    check(
        reason is None
        or (
            x.shape[2] < 9 and isinstance(reason, str) and reason and reason != "paused"
        ),
        "bad stop",
    )
    return x, e


def combine(first, more):
    """Keep the original early scores, tolerating only differences from batching."""
    x, t = validate(first)
    u, e = validate(more)
    n = min(x.shape[2], u.shape[2])
    check(
        np.array_equal(t[:, :, :n], e[:, :, :n])
        and np.allclose(x[:, :, :n], u[:, :, :n], rtol=0, atol=1e-6),
        "changed paired path",
    )
    if first["stopped"] or more["stopped"]:
        check(
            (not first["stopped"] or x.shape[2] >= u.shape[2])
            and (not more["stopped"] or u.shape[2] >= x.shape[2])
            and (
                not first["stopped"]
                or not more["stopped"]
                or first["stopped"] == more["stopped"]
            ),
            "incompatible termination",
        )
    if u.shape[2] > x.shape[2]:
        u[:, :, :n] = x
        x, t = u, e
    return dict(
        x=x[0].tolist(), end=t[0].tolist(), stopped=first["stopped"] or more["stopped"]
    )


def cached(event):
    if "error" in event:
        return dict(error=event["error"])
    a = event["traces"]
    paths = [a[k] for k in (SELECTIVE, FIVE) if k in a]
    check(1 <= len(paths) == len(a), "wrong arms")
    return combine(paths[0], paths[-1])


def direct(host, encoder, turn, seat, choices, salt):
    first = host.ask("path_begin", salt, choices, 9, {})
    if "error" in first:
        return dict(error=first["error"])
    check(first["stopped"] == "paused" and len(first["boundaries"]) == 1, "no preview")
    second = host.ask("path_finish", salt)
    check("error" not in second and second["stopped"] != "paused", "lost continuation")
    reply = dict(
        boundaries=first["boundaries"] + second["boundaries"], stopped=second["stopped"]
    )
    path = encode(encoder, reply, turn, seat, 2, limit=9)
    path["work"] = [first["work"], second["work"]]
    return path


def infer(t, w, method):
    """A missing checkpoint asks for more observations. Failure is never a vote."""
    x, e = validate(t)
    depth = x.shape[2]
    if method == "forecast":
        for h in STAGES:
            if h > depth:
                if not t["stopped"]:
                    return None
                v = values(x, e, depth, w["evaluator"])[0]
                break
            estimate, more = choose_depth(
                x[:, :, :h], e[:, :, :h], h, w["evaluator"], w["rule"]
            )
            if not more[0]:
                v = estimate[0]
                break
    elif method == "selective":
        plan = w["controller"]
        h = next_step(t, plan)
        if depth < h and not t["stopped"]:
            return None
        if h == 1:
            v = np.array([0.0, 0.0])
        elif depth < 3:
            v = control(x, e, depth, "two")[0]
        else:
            v = score(x, e, plan["long" if h == 9 and depth == 9 else "short"])[0]
    else:
        raise ValueError("unknown vote")
    n = min(h, depth)
    return dict(
        gap=float(v[1] - v[0]),
        requested=h,
        used=n,
        turns=2 + int((~e[:, :, : n - 1]).sum()),
        truncated=h > depth,
    )


def instructions(trace, w, first):
    out = dict(forecast=infer(trace, w, "forecast"))
    if not first:
        out["selective"] = infer(trace, w, "selective")
    return out


def decide(record, weights, fetch, repeat=False):
    """The public fingerprint fixes the draw sequence for all votes."""
    rng = sample_rng(record["observation"])
    ballots = []
    events = []
    extra = []
    failure = Counter()
    for j in range(4):
        salt = rng.getrandbits(56)
        src = None
        if j < len(record["samples"]):
            old = record["samples"][j]
            check(old["salt"] == salt, "different salt")
            src = cached(old)
        new = src
        if src is not None and "error" not in src:
            votes = instructions(src, weights, not ballots)
            if repeat or None in votes.values():
                new = None
        if new is None:
            ext = fetch(salt)
            extra.append(dict(salt=salt, trace=ext))
            if "error" in ext:
                check(src is None, "lost valid sample")
            else:
                x, _ = validate(ext)
                check(
                    (x.shape[2] == 9) == (ext["stopped"] is None),
                    "incomplete extension",
                )
                a, b = ext["work"]
                check(
                    len(a) == len(b) == 2
                    and all(
                        type(i) == int and type(k) == int and 0 <= i <= k
                        for i, k in zip(a, b, strict=True)
                    )
                    and (max(b) <= 160 or ext["stopped"] == "rollout work limit"),
                    "bad work",
                )
                if src is not None:
                    merged = combine(src, ext)
                    if repeat:
                        for k, v in instructions(src, weights, not ballots).items():
                            if v is not None:
                                other = infer(ext, weights, k)
                                check(
                                    other is not None
                                    and abs(other["gap"] - v["gap"]) <= 1e-6
                                    and other["requested"] == v["requested"],
                                    "different independent vote",
                                )
                    ext = merged
            new = ext
        if "error" in new:
            error = new["error"]
            failure[error] += 1
            events.append(dict(salt=salt, error=error))
            if error in UNSAMPLEABLE | {"long priority window"}:
                break
            continue
        repeat = False
        votes = instructions(new, weights, not ballots)
        check(None not in votes.values(), "missing deeper forecast")
        ballots.append(votes)
        events.append(dict(salt=salt, votes=votes))
        if len(ballots) == 2 or votes["forecast"]["gap"] < MARGIN / 2:
            break

    def finish(second, minimum):
        if not ballots:
            return "unavailable"
        x = ballots[0]["forecast"]["gap"]
        if x < minimum:
            return "weak"
        if len(ballots) < 2:
            return "insufficient"
        y = ballots[1][second]["gap"]
        return "change" if min(x, y) >= FLOOR and (x + y) / 2 >= MARGIN else "decline"

    return dict(
        events=events,
        extra=extra,
        errors=dict(failure),
        methods=dict(
            both=finish("forecast", MARGIN / 2),
            selective=finish("selective", MARGIN / 2),
            threshold=finish("selective", weights["threshold"]),
        ),
    )


def verify(record, weights, answer, repeat=False):
    items = iter(answer["extra"])

    def fetch(salt):
        item = next(items, None)
        check(item is not None and item["salt"] == salt, "missing supplement")
        return item["trace"]

    actual = decide(record, weights, fetch, repeat)
    check(actual == answer and next(items, None) is None, "changed votes")
