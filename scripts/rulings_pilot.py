"""Validate the frozen pilot, run it offline, and export per-ruling results."""

import argparse
import json
import re
import subprocess
from collections import Counter
from pathlib import Path

from stream_scryfall_blocks import build_block, iter_cards
from sync_rulings import ROOT, ruling_key

PILOT = ROOT / "crates/ironsmith-engine/tests/rulings/pilot.jsonl"
COMPLEX = PILOT.parents[1] / "complex_rulings/pilot.jsonl"


def normalized_text(row):
    return re.sub(r"[^\w]", "", row["comment"].casefold())


def load_cases(complex_suite=False):
    rows = list(iter_cards(COMPLEX if complex_suite else PILOT))
    ids = {row["id"] for row in rows}
    normalized = {normalized_text(row) for row in rows}
    if complex_suite:
        for old in iter_cards(PILOT):
            if old["id"] in ids or normalized_text(old) in normalized:
                raise ValueError(f"Overlap with original ruling r{old['id']}")
    counts = Counter(row["group"] for row in rows)
    if len(rows) != 500 or len(ids) != 500 or len(normalized) != 500:
        raise ValueError("Expected 500 distinct IDs and punctuation-normalized ruling texts")
    if len(counts) != 10 or set(counts.values()) != {50}:
        raise ValueError(f"Unexpected pilot distribution: {counts}")
    return {f"{row['group']}::r{row['id']}": row for row in rows}


def check_sources(cases, snapshot, catalog):
    keys = {ruling_key(row) for row in iter_cards(snapshot) if row["source"] == "wotc"}
    wanted = {row["oracle_id"] for row in cases.values()}
    cards = {c["oracle_id"]: c for c in iter_cards(catalog) if c.get("oracle_id") in wanted}
    errors = []
    for test, row in cases.items():
        if ruling_key(row) not in keys:
            errors.append(f"{test}: ruling removed or modified")
        c = cards.get(row["oracle_id"])
        if not c or c["name"] != row["card"]:
            errors.append(f"{test}: card missing or renamed")
            continue
        if c.get("card_faces"):
            c = {**c, **c["card_faces"][0], "card_faces": []}
        if build_block(c) != f"Name: {row['name']}\n{row['block']}":
            errors.append(f"{test}: compiler input changed")
    if errors:
        raise ValueError("\n".join(errors))


def results(cases, log, out):
    statuses = {}
    for test, status in re.findall(r"^test (\w+::r\d+) \.\.\. (ok|FAILED|ignored)\b", log, re.M):
        if test in statuses or test not in cases:
            raise ValueError(f"Unexpected or duplicate result: {test}")
        statuses[test] = status
    failures = dict(re.findall(
        r"^---- (\w+::r\d+) stdout ----\n(.*?)(?=^---- |^failures:|\Z)", log, re.M | re.S
    ))
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("w", encoding="utf-8") as f:
        for name, row in cases.items():
            result = dict(test=name, status=statuses.get(name, "missing"), **row)
            if name in failures:
                result["diagnostic"] = failures[name].strip()
            print(json.dumps(result, ensure_ascii=False), file=f)
    print(out, Counter(statuses.values()), "missing", len(cases) - len(statuses))
    return len(statuses) == len(cases) and set(statuses.values()) == {"ok"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-against", type=Path, help="Sync snapshot to verify before testing")
    parser.add_argument("--cards", type=Path, default=ROOT / "cards.json")
    parser.add_argument("--complex", action="store_true", help="Run the second 500 interaction cases")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    cases = load_cases(args.complex)
    target = "complex_rulings" if args.complex else "rulings"
    output = args.out or ROOT / "output" / f"{target}-pilot.jsonl"
    if args.check_against:
        check_sources(cases, args.check_against, args.cards)
    with subprocess.Popen(
        ["cargo", "test", "-p", "ironsmith-engine", "--test", target,
         "--", "--include-ignored", "--format", "pretty", "--color", "never"],
        cwd=ROOT, stdout=subprocess.PIPE, text=True,
    ) as run:
        lines = []
        for line in run.stdout:
            print(line, end="", flush=True)
            lines.append(line)
    complete = results(cases, "".join(lines), output)
    return run.returncode or int(not complete)


if __name__ == "__main__":
    raise SystemExit(main())
