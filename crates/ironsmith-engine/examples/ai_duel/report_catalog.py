"""Compare matched two-seat deals and count actual fallback use in completed games."""

from collections import Counter, defaultdict
from pathlib import Path
import argparse
import json
import math


def completed(rows):
    return [g for g in rows if not g["error"]]


def outcomes(rows):
    wins = losses = draws = 0
    for g in completed(rows):
        if g["winner"] is None:
            draws += 1
        elif g["seat"] == g["winner"]:
            wins += 1
        else:
            losses += 1
    return dict(wins=wins, losses=losses, draws=draws)


def completion(rows):
    errors = Counter(g["error"][:120] for g in rows if g["error"])
    return dict(
        attempted=len(rows), completed=len(completed(rows)), errors=dict(errors)
    )


def tally(seats):
    counts = defaultdict(lambda: [0] * 5)
    for g, seat in seats:
        if g["error"]:
            raise ValueError("cannot count a partial game")
        for kind, row in g["categories"][seat].items():
            if len(row) != 5 or not (
                0 <= row[4] <= row[3] <= row[2] <= row[0]
                and 0 <= row[1] <= row[0] - row[3]
            ):
                raise ValueError("invalid arena counters")
            counts[kind] = [a + b for a, b in zip(counts[kind], row)]
    total, fallback, eligible, neural, changed = (
        [sum(x) for x in zip(*counts.values())] if counts else [0] * 5
    )
    return dict(
        total=total,
        fallback=fallback,
        paired_choices=eligible,
        neural=neural,
        overrides=changed,
        rate=fallback / total if total else None,
        categories=dict(counts),
    )


def compare(data, reference, arena):
    def key(g):
        return (tuple(g["pair"]), g["seed"])

    bases = {key(g): g for g in reference}
    if len(bases) != len(reference) or any(
        g["seat"] != 2 or g["probe"] for g in reference
    ):
        raise ValueError("expected one baseline per shuffle")
    groups = defaultdict(dict)
    for g in arena:
        k = key(g)
        if (
            k not in bases
            or g["seat"] not in (0, 1)
            or g["probe"]
            or g["seat"] in groups[k]
        ):
            raise ValueError("unexpected or duplicate arena game")
        groups[k][g["seat"]] = g
    if groups.keys() != bases.keys() or any(
        set(group) != {0, 1} for group in groups.values()
    ):
        raise ValueError("missing arena game")

    def fmt(k):
        a, b = (data["decks"][i] for i in k[0])
        if a["split"] != "test" or b["split"] != "test" or a["format"] != b["format"]:
            raise ValueError("unmatched format or training deck")
        return a["format"]

    def summary(keys):
        pairs = [k for k in keys if all(not g["error"] for g in groups[k].values())]
        triples = [k for k in pairs if not bases[k]["error"]]
        games = [g for k in keys for g in groups[k].values()]
        paired = [g for k in pairs for g in groups[k].values()]
        advantage = Counter()
        for k in pairs:
            stats = outcomes(groups[k].values())
            advantage[
                (
                    "ahead"
                    if stats["wins"] > stats["losses"]
                    else "behind" if stats["losses"] > stats["wins"] else "even"
                )
            ] += 1
        m, n = advantage["ahead"], advantage["behind"]
        p = min(
            1.0,
            2 * sum(math.comb(m + n, i) for i in range(min(m, n) + 1)) / 2 ** (m + n),
        )
        rates = []
        for items in [
            [(bases[k], s) for k in triples for s in [0, 1]],
            [(groups[k][s], s) for k in triples for s in [0, 1]],
        ]:
            stats = tally(items)
            rates.append(stats["rate"])
        return dict(
            baseline=completion([bases[k] for k in keys]),
            arena=completion(games),
            matched_fallback_rates=rates,
            raw=outcomes(games),
            paired=outcomes(paired),
            deals=len(pairs),
            triple_complete=len(triples),
            pair_outcomes=dict(advantage),
            sign_p=p,
        )

    matched = [k for k in bases if all(not g["error"] for g in groups[k].values())]
    triples = [k for k in matched if not bases[k]["error"]]
    return dict(
        overall=summary(list(bases)),
        formats={
            f: summary([k for k in bases if fmt(k) == f])
            for f in sorted(set(map(fmt, bases)))
        },
        baseline=tally([(g, s) for g in completed(reference) for s in [0, 1]]),
        matched_baseline=tally([(bases[k], s) for k in triples for s in [0, 1]]),
        matched_candidate=tally([(groups[k][s], s) for k in triples for s in [0, 1]]),
        opponent=tally([(groups[k][s], 1 - s) for k in matched for s in [0, 1]]),
        candidate=tally([(groups[k][s], s) for k in matched for s in [0, 1]]),
    )


def check_policy(model, reference, arena, predecessor=None):
    """Compare answers on a fixed prompt distribution and verify native inference."""
    head = model["prompts"]

    def predict(m, head=head):
        if m["kind"] not in head["kinds"]:
            return False
        activations = [
            max(0.0, bias + sum(v * w for v, w in zip(m["row"], weights, strict=True)))
            for bias, weights in zip(head["bias"], head["input"], strict=True)
        ]
        return sum(x * w for x, w in zip(activations, head["output"], strict=True)) > 0

    fixed = defaultdict(Counter)
    for g in completed(reference):
        for m in g["menus"]:
            c = fixed[m["kind"]]
            c["pairs"] += 1
            c["neural"] += int(m["kind"] in head["kinds"])
            expected = predict(m, predecessor["prompts"]) if predecessor else False
            if expected != m["alt"]:
                raise ValueError("baseline decision mismatch")
            c["changed"] += int(predict(m) != m["alt"])
    checked = 0
    for g in completed(arena):
        for m in g["menus"]:
            if m["p"] == g["seat"]:
                if predict(m) != m["alt"]:
                    raise ValueError("native decision disagrees with exported network")
                checked += 1
            elif m["alt"] != (
                predict(m, predecessor["prompts"]) if predecessor else False
            ):
                raise ValueError("unexpected intervention on the baseline seat")
    return dict(fixed_menus=dict(fixed), verified_arena_choices=checked)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ["decks", "reference", "arena"]:
        p.add_argument(key, type=Path)
    p.add_argument("--candidate", type=Path)
    p.add_argument("--predecessor", type=Path)
    opts = p.parse_args()
    games = lambda path: [json.loads(l) for l in path.read_text().splitlines()]
    result = compare(
        json.loads(opts.decks.read_text()), games(opts.reference), games(opts.arena)
    )
    if opts.candidate:
        result["audit"] = check_policy(
            json.loads(opts.candidate.read_text()),
            games(opts.reference),
            games(opts.arena),
            json.loads(opts.predecessor.read_text()) if opts.predecessor else None,
        )
    print(json.dumps(result, indent=2, sort_keys=True))
