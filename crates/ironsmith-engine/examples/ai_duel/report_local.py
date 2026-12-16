"""Audit and compare two-seat local policy trials, keeping deck pairs intact."""

import argparse
from collections import Counter, defaultdict
from hashlib import sha256
import json
from math import comb
from pathlib import Path
from random import Random

from report_catalog import check_policy, completion, outcomes, tally
from run_catalog import matchups


def sign(a, b):
    return min(
        1.0, 2 * sum(comb(a + b, i) for i in range(min(a, b) + 1)) / 2 ** (a + b)
    )


def by_pair(rows):
    groups = defaultdict(list)
    for row in rows:
        groups[row["seed"]].append(row)
    return groups


def validate(data, rows, deals, offset):
    expected = {
        (14100000 + 10000 * offset + 100 * n + j, seat): pair
        for n, pair in matchups(data, "test", offset)
        for j in range(deals)
        for seat in (0, 1)
    }
    for row in rows:
        if (
            row["probe"]
            or expected.pop((row["seed"], row["seat"]), None) != row["pair"]
        ):
            raise ValueError("wrong deal, seat, or deck pair")
        if not row["error"] and row["winner"] not in (None, 0, 1):
            raise ValueError("invalid winner")
    if expected:
        raise ValueError("missing seats")


def grouped_score(groups):
    ahead = behind = even = 0
    for rows in groups:
        result = outcomes(rows)
        w, l = result["wins"], result["losses"]
        ahead += int(w > l)
        behind += int(w < l)
        even += int(w == l)
    return dict(ahead=ahead, behind=behind, even=even, sign_p=sign(ahead, behind))


def summarize(data, rows):
    paired = [
        group
        for group in by_pair(rows).values()
        if len(group) == 2 and all(not g["error"] for g in group)
    ]
    valid = [g for pair in paired for g in pair]
    counts = outcomes(valid)
    formats = defaultdict(list)
    pairs = defaultdict(list)
    for row in valid:
        fmt = data["decks"][row["pair"][0]]["format"]
        formats[fmt].append(row)
        pairs[tuple(row["pair"])].append(row)
    return dict(
        completion=completion(rows),
        paired_games=len(valid),
        record=counts,
        deals=grouped_score(paired),
        matchups=grouped_score(pairs.values()),
        formats={fmt: outcomes(group) for fmt, group in sorted(formats.items())},
        details=[
            dict(
                pair=list(k),
                format=data["decks"][k[0]]["format"],
                names=[data["decks"][i]["name"] for i in k],
                **outcomes(v)
            )
            for k, v in sorted(pairs.items())
        ],
    )


def interval(details):
    # Resample full deck matchups within format. Each pair keeps all its
    # shuffles and both candidate seats. Exploratory with few distinct pairs.
    groups = defaultdict(list)
    for item in details:
        n = item["wins"] + item["losses"] + item["draws"]
        groups[item["format"]].append((item["wins"] + 0.5 * item["draws"], n))
    rng = Random(18018)
    samples = []
    for _ in range(10000):
        total = points = 0
        for group in groups.values():
            for _ in group:
                x, n = rng.choice(group)
                total += n
                points += x
        samples.append(points / total)
    samples.sort()
    return [samples[249], samples[9749]]


def verify_retries(raw, final):
    before, after = by_pair(raw), by_pair(final)
    retried = []
    for seed, rows in before.items():
        if any(g["error"] for g in rows):
            retried.append(seed)
        elif sorted(rows, key=lambda g: g["seat"]) != sorted(
            after[seed], key=lambda g: g["seat"]
        ):
            raise ValueError("a successful pair changed")
    return sorted(retried)


def compare(root, manifest, name, prior, candidate, deals, offset):
    def read(label):
        return json.loads((root / (label + ".json")).read_text())

    def games(suffix):
        with (root / (name + suffix + ".jsonl")).open() as source:
            result = [json.loads(l) for l in source]
        validate(data, result, deals, offset)
        return result

    data = read(manifest)
    raw = games("")
    rows = games("-final")
    summary = summarize(data, rows)
    summary["retried_seeds"] = verify_retries(raw, rows)
    summary["prior"] = prior
    summary["candidate"] = candidate
    summary["raw"] = completion(raw)
    summary["schedule"] = dict(manifest=manifest, deals_per_pair=deals, offset=offset)
    summary["sha256"] = {
        k: sha256((root / (k + ".json")).read_bytes()).hexdigest()
        for k in (prior, candidate, manifest)
    }
    summary["score_interval"] = interval(summary["details"])
    summary["prompt_audit"] = check_policy(read(candidate), [], rows, read(prior))
    valid = [
        row
        for pair in by_pair(rows).values()
        if all(not x["error"] for x in pair)
        for row in pair
    ]
    for key, other in [("challenger", 0), ("opponent", 1)]:
        events = Counter()
        for row in valid:
            if "events" in row:
                events.update(row["events"][row["seat"] ^ other])
        summary[key] = dict(
            events=events, prompts=tally([(g, g["seat"] ^ other) for g in valid])
        )
    summary["cancelled_actions"] = sum(x["cancelled"] for x in valid)
    summary["discarded_plans"] = sum(x["discarded_plans"] for x in valid)
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    for k in ("manifest", "name", "prior", "candidate"):
        parser.add_argument(k)
    parser.add_argument("--deals", type=int, required=True)
    parser.add_argument("--offset", type=int, default=0)
    print(json.dumps(compare(**vars(parser.parse_args())), allow_nan=False, indent=2))
