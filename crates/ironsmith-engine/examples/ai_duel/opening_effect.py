"""Estimate the effect of switching opening policies on a random deal.

Each list and seat has one uniformly sampled disagreement, the first one
in an exchangeable sequence. Weight its result by that stratum's fraction
of changed decisions. Identical first decisions have zero policy effect
when the remaining policy is frozen. Report selected and estimated
effects separately. A bootstrap samples lists with both seats together.
"""

from collections import Counter, defaultdict
from pathlib import Path
import json, random
from opening_transfer import audit, chosen


def summarize(blocks, draws=4000):
    # Columns are screened, changed, sum of change-count times paired gain,
    # number selected, paired gain on selected deals, and net effect of
    # vetoing earlier keeps only. Includes lists without a disagreement.
    n, changes, diff, m, net, veto = map(sum, zip(*blocks))
    if n <= 0:
        raise ValueError("empty screen")
    rng = random.Random(760130)
    vals = []
    if len(blocks) > 1 and m:
        for _ in range(draws):
            idx = rng.choices(blocks, k=len(blocks))
            vals.append(sum(b[2] for b in idx) / sum(b[0] for b in idx))
        vals.sort()
    return dict(
        lists=len(blocks),
        screened=n,
        changed=changes,
        deals=m,
        selected_delta=net / m if m else None,
        estimated_delta=diff / n,
        estimated_veto_delta=veto / n,
        interval=(
            [vals[int(0.025 * draws)], vals[int(0.975 * draws) - 1]] if vals else None
        ),
    )


def evaluate(data, rows, meta, run, count):
    scores = audit(data, rows, meta, run, count)
    groups = defaultdict(list)
    flagged = []
    unflagged = defaultdict(Counter)
    for r in rows:
        i = r["pair"][0]
        d = data["decks"][i]
        games = iter(r["games"])
        block = [0] * 6
        for seat, c in enumerate(chosen(r, run, count)):
            block[0] += count
            if c is None:
                continue
            changed = sum(a["redraw"][0] != a["redraw"][1] for a in r["screen"][seat])
            a, b = (next(games) for _ in range(2))
            # A new decision cannot change the opponent's opening choice
            # because reshuffles are per-seat and the lists are unchanged.
            if a["events"][1 - seat].get("mulligans", 0) != b["events"][1 - seat].get(
                "mulligans", 0
            ):
                raise ValueError("opponent opening drift")
            # Keep every scheduled result. A guard firing can depend on the
            # policy, so removing those pairs is only a sensitivity check.
            counts = [[g["cycle_breaks"], g["discarded_plans"]] for g in (a, b)]
            if any(type(x) != int or x < 0 for pair in counts for x in pair):
                raise ValueError("missing guard count")

            def points(g):
                return 0.5 if g["winner"] is None else int(g["winner"] == seat)

            delta = points(b) - points(a)
            if any(sum(v) for v in counts):
                flagged.append(
                    dict(
                        deck=d["id"],
                        seed=a["seed"],
                        style=d["style"],
                        counts=counts,
                        delta=delta,
                    )
                )
            else:
                for key in ("all", "style/" + d["style"]):
                    unflagged[key].update(
                        deals=1,
                        old_points=points(a),
                        new_points=points(b),
                        gain=delta > 0,
                        loss=delta < 0,
                    )
            block[1] += changed
            block[2] += changed * delta
            block[3] += 1
            block[4] += delta
            if c["redraw"][1]:
                block[5] += changed * delta
        for key in ("all", "style/" + d["style"], "format/" + d["format"]):
            groups[key].append(block)
    scores["list_blocks"] = groups["all"]
    scores["weighted"] = {k: summarize(v) for k, v in groups.items()}
    scores["guard_pairs"] = flagged
    scores["without_guard_pairs"] = unflagged
    return scores


def from_folder(root, name="transfer", run=1):
    read = lambda n: json.loads((root / n).read_bytes())
    from outcome_games import digest

    meta = [read("workers.json")["75"]] + [
        digest(root / n) for n in ("fresh.json", "v73.json", "v74.json")
    ]
    model = read("v73.json")
    head = read("v74.json")["human_opening"]
    if not (
        head["veto_only"] is False
        and read("v74.json") == dict(model, outcome_version=74, human_opening=head)
        and read("v75.json")
        == dict(model, outcome_version=75, human_opening=dict(head, veto_only=True))
    ):
        raise ValueError("not an opening-only intervention")
    rows = list(map(json.loads, (root / (name + ".jsonl")).read_text().splitlines()))
    if [{k: v for k, v in r.items() if k != "games"} for r in rows] != read(
        name + ".screen"
    ):
        raise ValueError("screen drift")
    return evaluate(read("fresh.json"), rows, meta, run, 32)


def aggregate(data, reports):
    """Keep repeated measurements clustered by list, including unchanged seats."""
    grouped = defaultdict(list)
    totals = defaultdict(Counter)
    clean = defaultdict(Counter)
    guards = []
    for r in reports:
        for k, v in r["groups"].items():
            totals[k].update(v)
        for k, v in r["without_guard_pairs"].items():
            clean[k].update(v)
        guards.extend(r["guard_pairs"])
    blocks = [r["list_blocks"] for r in reports]
    for d, *parts in zip(data["decks"], *blocks, strict=True):
        block = list(map(sum, zip(*parts, strict=True)))
        for key in ("all", "style/" + d["style"], "format/" + d["format"]):
            grouped[key].append(block)
    result = {k: summarize(v) for k, v in grouped.items()}
    for k, v in result.items():
        if (v["screened"], v["changed"], v["deals"]) != (
            totals[k]["screened"],
            totals[k]["disagreements"],
            totals[k]["deals"],
        ):
            raise ValueError("inconsistent exposure")
    return dict(
        groups=totals, weighted=result, guard_pairs=guards, without_guard_pairs=clean
    )


if __name__ == "__main__":
    import sys

    print(json.dumps(from_folder(Path(sys.argv[1])), sort_keys=True, indent=2))
