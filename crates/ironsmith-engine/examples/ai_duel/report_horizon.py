"""Validate paired trials, account for horizon decisions and score fixed-length rollouts."""

import argparse
from collections import Counter
from pathlib import Path
import json
from academy_bench import collect, paired, read

KINDS = ("resource", "defense", "target")


def turns(files):
    out = {}
    reference = None
    for file in files:
        rows = list(map(json.loads, file.read_text().splitlines()))
        indexes = [(r["seed"], r["kind"], r["seat"]) for r in rows]
        if (
            not indexes
            or len(set(s for s, _, _ in indexes)) != len(rows)
            or any(k != s % 3 or p != int(k != 0) for s, k, p in indexes)
        ):
            raise ValueError("missing, repeated or mislabeled positions")
        if reference is not None and indexes != reference:
            raise ValueError("unaligned positions")
        reference = indexes
        result = {}
        for kind in (*KINDS, "all"):
            sub = [r for r in rows if kind == "all" or KINDS[r["kind"]] == kind]
            if any(r["winner"] not in (0, 1, None) for r in sub):
                raise ValueError("invalid result")
            w = sum(r["winner"] == r["seat"] for r in sub)
            l = sum(r["winner"] == 1 - r["seat"] for r in sub)
            result[kind] = dict(
                n=len(sub),
                wins=w,
                losses=l,
                pending=len(sub) - w - l,
                score=sum(r["score"] for r in sub),
            )
        out[file.stem] = result
    return out


def records(root, folder):
    manifest = read(root / folder / "manifest.json")
    by = {}
    for _, _, seed in manifest["jobs"]:
        for raw in map(
            json.loads, (root / folder / f"{seed}.jsonl").read_text().splitlines()
        ):
            by[seed, raw["seat"]] = raw["events"][raw["seat"]]
    for row in collect(root, [folder]):
        e = by[row["seed"], row["seat"]]
        row["rival"] = manifest["rival"]
        for key in (*KINDS, "keep"):
            row["horizon_" + key] = e.get("horizon_" + key, 0)
        yield row


def stats(rows):
    if not rows or len({(r["model"], r["rival"]) for r in rows}) != 1:
        raise ValueError("mixed or missing models")
    summary = paired(rows)
    summary["academy_interventions"] = summary.pop("interventions")
    summary["horizon_interventions"] = sum(
        any(r["horizon_" + k] for k in KINDS) for r in rows
    )
    summary["horizon_actions"] = {
        k: sum(r["horizon_" + k] for r in rows) for k in (*KINDS, "keep")
    }
    summary["formats"] = dict(Counter(r["format"] for r in rows))
    return summary


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("root", type=Path)
    p.add_argument("groups", nargs="*")
    p.add_argument("--turns", nargs="+", type=Path)
    args = p.parse_args()
    results = {f: stats(list(records(args.root, f))) for f in args.groups}
    if args.turns:
        results["turns"] = turns(args.turns)
    print(json.dumps(results, indent=2))
