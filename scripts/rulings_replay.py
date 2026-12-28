"""Repeat failed native ruling assertions in reverse order, without reselecting cases."""

import argparse
import os
from pathlib import Path

from rulings_corpus import OUT, run, write_rows
from stream_scryfall_blocks import iter_cards


def key(case):
    return case["id"], case["family"], case["scenario"]


def select_failures(source):
    """Refuse incomplete or stale observations, including partial plan-only output."""
    observed = {}
    for result in iter_cards(source / "observed.jsonl"):
        if key(result) in observed:
            raise ValueError(f"Duplicate response for {key(result)}")
        observed[key(result)] = result
    plan = list(iter_cards(source / "plan.jsonl"))
    expected = [key(c) for job in plan for c in job["cases"]]
    if set(expected) != observed.keys() or len(expected) != len(observed):
        raise ValueError("Plan and observations differ")
    failures = {k: r for k, r in observed.items() if r["status"] == "failed"}
    repeat = []
    for job in reversed(plan):
        cases = [c for c in reversed(job["cases"]) if key(c) in failures]
        if cases:
            repeat.append(dict(job, cases=cases))
    return failures, repeat


def compare(failures, observed):
    pending = set(failures)
    results = []
    for current in observed:
        k = key(current)
        if k not in pending:
            raise ValueError(f"Duplicate or unexpected replay for {k}")
        pending.remove(k)
        first = failures[k].get("diagnostic", "")
        repeat = current.get("diagnostic", "")
        results.append(dict(id=k[0], family=k[1], scenario=k[2], status=current["status"],
                            identical=first == repeat, first=first, repeat=repeat))
    if pending:
        raise ValueError(f"Missing {len(pending)} replay results")
    return sorted(results, key=key)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path, help="Completed native corpus run")
    p.add_argument("--out", type=Path, default=OUT / "rulings-replay")
    args = p.parse_args()
    if args.source.resolve() == args.out.resolve():
        p.error("Use a different output directory to preserve the original run")
    failures, repeat = select_failures(args.source)
    args.out.mkdir(parents=True, exist_ok=True)
    plan = args.out / "plan.jsonl"
    raw = args.out / "observed.jsonl"
    write_rows(plan, repeat)
    os.environ.setdefault("RULINGS_WORKERS", "2")
    if repeat:
        if run(plan, raw):
            raise RuntimeError("The native replay did not complete")
    else:
        write_rows(raw, [])
    results = compare(failures, iter_cards(raw))
    write_rows(args.out / "replay.jsonl", results)
    reproduced = sum(r["status"] == "failed" for r in results)
    identical = sum(r["status"] == "failed" and r["identical"] for r in results)
    print(f"{reproduced}/{len(results)} failed again, {identical} with identical diagnostics")
    return int(reproduced != len(results))


if __name__ == "__main__":
    raise SystemExit(main())
