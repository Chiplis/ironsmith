"""Select outstanding failed checks without also selecting other checks for those cards."""

import argparse
from pathlib import Path

from ruling_families import draftactions
from rulings_corpus import write_rows
from rulings_replay import key
from stream_scryfall_blocks import iter_cards


def outstanding(ledger, verified):
    """Join on scenario as well as family and ordinal. Fail closed on drift."""
    failed = {}
    for row in ledger:
        for case in row["checks"]:
            if case["status"] != "failed":
                continue
            case = {"id": row["id"], **case}
            k = key(case)
            if k in failed or case["id"] != row["id"]:
                raise ValueError(f"Invalid failure record {k}")
            failed[k] = dict(case, card=row["card"], comment=row["comment"])
    for case in verified:
        if case["result"] != "passed" or case["prior"] != "failed":
            continue
        k = key(case)
        if k not in failed or failed[k]["card"] != case["card"]:
            raise ValueError(f"Unknown or duplicate verified failure {k}")
        del failed[k]
    return failed


def restrict_plan(plan, failed):
    remaining = failed.copy()
    selected = []
    for job in plan:
        cases = []
        for case in job["cases"]:
            k = key(case)
            if k not in failed:
                continue
            if (k not in remaining or case["comment"] != remaining[k]["comment"]
                    or job["name"] != remaining[k]["card"]):
                raise ValueError(f"Duplicate or changed case {k}")
            del remaining[k]
            # The frozen plan contains placeholders for draft choices that
            # did not exist at audit time. Keep the original label in the
            # ledger, but run the executable scenario when one is available.
            if case["family"] == "draftactions" and case["scenario"].startswith("unsupported:"):
                selector_row = dict(case, card=job["name"], id=case.get("fixture_id", case["id"]))
                current = draftactions.select(selector_row, None)
                if current and not current.startswith("unsupported:"):
                    case = dict(case, scenario=current)
            cases.append(case)
        if cases:
            selected.append(dict(job, cases=cases))
    if remaining:
        raise ValueError(f"No scenario found for {len(remaining)} failures including {next(iter(remaining))}")
    return selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ledger", type=Path, required=True)
    parser.add_argument("--verified", type=Path, action="append", required=True)
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    verified = (case for path in args.verified for case in iter_cards(path))
    failed = outstanding(iter_cards(args.ledger), verified)
    jobs = restrict_plan(iter_cards(args.plan), failed)
    args.out.mkdir(parents=True, exist_ok=True)
    for filename in ("base.jsonl", "plan.jsonl"):
        if (args.out / filename).exists():
            raise FileExistsError(args.out / filename)
    write_rows(args.out / "base.jsonl", failed.values())
    write_rows(args.out / "plan.jsonl", jobs)
    print(f"{len(failed)} failed checks in {len(jobs)} card groups")


if __name__ == "__main__":
    main()
