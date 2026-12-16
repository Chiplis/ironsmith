"""Five-turn comparisons whose approval does not depend on which valid draw comes first."""

from math import isfinite
from jepa_frontier import check
from jepa_path_player import MARGIN, FLOOR, sample_rng
from jepa_worlds import UNSAMPLEABLE, fingerprint
from jepa_resample import FIVE, draw, assess


def verdict(gaps, attempts, last_error=None):
    """A single bad result is a veto only when no second result can pass the final test."""
    check(
        0 <= len(gaps) <= 2
        and len(gaps) <= attempts <= 4
        and all(isfinite(v) and -1 <= v <= 1 for v in gaps),
        "invalid gaps",
    )
    if len(gaps) == 2:
        return "change" if min(gaps) >= FLOOR and sum(gaps) / 2 >= MARGIN else "decline"
    if gaps and gaps[0] < FLOOR:
        return "veto"
    if (
        attempts == 4
        or last_error in UNSAMPLEABLE
        or last_error == "long priority window"
    ):
        return "insufficient" if gaps else "unavailable"
    return None


def fixed_event(event):
    if "error" in event:
        check(
            set(event) == {"error", "salt"} and isinstance(event["error"], str),
            "scored error",
        )
        return dict(event)
    return dict(salt=event["salt"], traces={FIVE: event["traces"][FIVE]})


def play(obs, choices, weights, source):
    check(len(choices) == 2 and choices[0] != choices[1], "expected two actions")
    rng = sample_rng(obs)
    events = []
    gaps = []
    prompts = 0
    stop = None
    while stop is None:
        salt = rng.getrandbits(56)
        event = source(salt)
        check(
            event == fixed_event(event)
            and event["salt"] == salt
            and all(t["salt"] != salt for t in events),
            "wrong draw",
        )
        events.append(event)
        if "error" not in event:
            trace = event["traces"][FIVE]
            v = assess(FIVE, trace, weights)
            check(len(v) == 2 and all(0 <= x <= 1 for x in v), "invalid score")
            gaps.append(float(v[1] - v[0]))
            prompts += sum(trace["work"][0])
        stop = verdict(gaps, len(events), event.get("error"))
    return dict(
        observation=obs,
        choices=choices,
        samples=events,
        gaps=gaps,
        status=stop,
        prompts=prompts,
        choice=choices[int(stop == "change")],
    )


def replay(result, weights):
    stream = iter(result["samples"])

    def fetch(salt):
        event = next(stream, None)
        check(event is not None, "missing draw")
        return event

    rec = play(result["observation"], result["choices"], weights, fetch)
    check(next(stream, None) is None and rec == result, "different forecast")


def live(host, encoder, row, alt, weights):
    check(
        set(row).isdisjoint({"truth", "winner", "end", "seed", "sampled_opponent"})
        and row.get("node", 0) == 0
        and 0 <= alt < bytes.fromhex(row["x"])[4],
        "expected visible menu",
    )
    choices = [row["base"], alt]

    def forecast(salt):
        return draw(
            host, encoder, row["actor"], row["turn"], choices, salt, weights, [FIVE]
        )

    return play(fingerprint(row), choices, weights, forecast)


def needs_extra(record):
    fixed = record["arms"][FIVE]
    gaps = fixed["gaps"]
    n = fixed["attempts"]
    return (
        fixed["status"] == "weak"
        and len(gaps) == 1
        and FLOOR <= gaps[0] < MARGIN / 2
        and n < 4
    )


def reuse(record, weights):
    check(not needs_extra(record), "second draw required")
    # A failed sample still consumes its original slot.
    itr = iter(record["samples"][: record["arms"][FIVE]["attempts"]])

    def source(salt):
        event = next(itr, None)
        check(event is not None, "short archive")
        return fixed_event(event)

    return play(record["observation"], record["choices"], weights, source)


def verify_extra(old, new, weights):
    check(
        needs_extra(old)
        and old["observation"] == new["observation"]
        and old["choices"] == new["choices"],
        "different decision",
    )
    n = old["arms"][FIVE]["attempts"]
    check(
        n < len(new["samples"])
        and new["samples"][:n] == [fixed_event(t) for t in old["samples"][:n]],
        "first draw changed",
    )
    replay(new, weights)
