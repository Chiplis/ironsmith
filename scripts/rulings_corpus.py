"""Plan, execute and reconcile per-card Wizards ruling scenarios."""
import argparse
import hashlib
import importlib
import json
import os
import subprocess
from collections import Counter
from pathlib import Path

from sync_rulings import ROOT, ruling_key
from stream_scryfall_blocks import build_block, iter_cards

OUT = ROOT / "output"
FAMILIES = Path(__file__).parent / "ruling_families"
CATALOG = ROOT / "web/ui/public/cards/index.json"
REFERENCE = OUT / "wotc-rulings-20261227.jsonl"
REFERENCE_INDEX = Path(__file__).with_name("ruling_fixtures_20261227.txt")


def fixture_key(row):
    """Content key for a test input, independent of row order and card name."""
    return hashlib.sha256(json.dumps(ruling_key(row)).encode()).hexdigest()[:24]


def reference_ids(index=REFERENCE_INDEX):
    # Each line is fixture_key(row) for one row of the original snapshot.
    # Inserting a card in a later export cannot renumber historical fixtures.
    keys = index.read_text(encoding="ascii").splitlines()
    ids = {key: i for i, key in enumerate(keys, 1)}
    if len(ids) != len(keys) or any(len(k) != 24 for k in keys):
        raise ValueError(f"Duplicate or malformed fixture IDs in {index}")
    return ids


def pilots():
    prior = {}
    for suite in ("rulings", "complex_rulings"):
        path = OUT / f"{suite}-pilot.jsonl"
        if path.exists():
            for r in iter_cards(path):
                if r["status"] in ("ok", "FAILED"):
                    prior[ruling_key(r)] = dict(
                        family=suite, scenario=r["test"],
                        status="passed" if r["status"] == "ok" else "failed",
                        diagnostic=r.get("diagnostic", ""),
                    )
    return prior


def card_index(cards):
    # Prices, printings and art account for most of a Scryfall dump. Keep
    # only game data in memory while matching the full ruling corpus.
    omit = {"image_uris", "related_uris", "purchase_uris", "finishes", "artist_ids",
            "all_parts", "prices", "legalities", "games", "frame_effects", "promo_types",
            "produced_mana", "multiverse_ids"}
    return {c["oracle_id"]: {k: v for k, v in c.items() if k not in omit and not k.endswith("_uri")}
            for c in iter_cards(cards) if c.get("oracle_id")}


def plan(snapshot, cards, families, only_ids=None):
    original = reference_ids()
    previous = pilots()
    routes = {r["name"]: r["route"] for r in json.loads(CATALOG.read_text())["cards"]}
    selectors = {p.stem: importlib.import_module(f"ruling_families.{p.stem}").select
                 for p in sorted(FAMILIES.glob("*.py")) if not p.stem.startswith("_")
                 and (not families or p.stem in families)}
    if set(families) - selectors.keys():
        raise ValueError(f"Unknown families: {set(families) - selectors.keys()}")
    by_id = card_index(cards)
    ledger = {}
    jobs = {}
    for i, row in enumerate(iter_cards(snapshot), 1):
        if row["source"] != "wotc":
            raise ValueError("Expected joined Wizards snapshot")
        row["id"] = i
        row["checks"] = []
        ledger[i] = row
        oid = row["oracle_id"]
        if oid not in by_id:
            row["status"] = "outside_catalog"
            continue
        card = by_id[oid]
        if row["card"] != card["name"]:
            raise ValueError(f"Stale card name at {i}")
        if ruling_key(row) in previous:
            row["checks"].append(previous[ruling_key(row)])
            continue
        if only_ids is not None and i not in only_ids:
            continue
        fixture_id = original.get(fixture_key(row), 0)
        selector_row = dict(row, id=fixture_id)
        for family, select in selectors.items():
            scenario = select(selector_row, card)
            if not scenario:
                continue
            if not isinstance(scenario, str):
                raise ValueError((family, scenario))
            names = [f["name"] for f in card.get("card_faces") or [card]]
            job = jobs.setdefault(oid, dict(name=card["name"], faces=names,
                    route=routes.get(names[0]) or routes.get(card["name"]), cases=[]))
            if not job["route"] and len(names) == 1:
                # The playable catalog excludes Attractions. Attempt to
                # compile their source without changing catalog policy.
                block = build_block(card, include_excluded=True)
                if block:
                    job["block"] = block.split("\n", 1)[1]
            job["cases"].append(dict(id=i, fixture_id=fixture_id, comment=row["comment"],
                                     family=family, scenario=scenario))
            row["checks"].append(dict(family=family, scenario=scenario, status="missing"))
    return ledger, jobs


def reconcile(ledger, results):
    for result in results:
        row = ledger[result["id"]]
        check, = [c for c in row["checks"] if c["family"] == result["family"]
                  and c["scenario"] == result["scenario"]]
        if check["status"] != "missing":
            raise ValueError(f"Duplicate result {result}")
        check.update(result)
    for row in ledger.values():
        if row.get("status") == "outside_catalog":
            continue
        statuses = {c["status"] for c in row["checks"]}
        row["status"] = next((s for s in ("failed", "fixture_error", "missing", "unsupported", "passed")
                              if s in statuses), "unassigned")


def write_rows(path, rows):
    with path.open("w", encoding="utf-8") as out:
        for r in rows:
            print(json.dumps(r, ensure_ascii=False), file=out)


def run(path, raw):
    cmd = ["cargo", "test", "-p", "ironsmith-engine", "--test", "rulings_corpus",
           "--", "--ignored", "--nocapture"]
    env = dict(os.environ, RULINGS_PLAN=str(path.resolve()))
    env.setdefault("RUST_MIN_STACK", str(256 * 1024 * 1024))
    with raw.open("w") as out, subprocess.Popen(cmd, cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE, text=True) as proc:
        for line in proc.stdout:
            if line.startswith("RULING_RESULT "):
                out.write(line.removeprefix("RULING_RESULT "))
                out.flush()
            else:
                print(line, end="", flush=True)
    return proc.returncode


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--snapshot", type=Path, default=REFERENCE)
    parser.add_argument("--cards", type=Path, default=ROOT / "cards.json")
    parser.add_argument("--family", action="append", default=[])
    parser.add_argument("--id", type=int, action="append", help="Limit new scenarios to a frozen snapshot row")
    parser.add_argument("--retry", type=Path, help="Prior ledger with failed or missing scenarios")
    parser.add_argument("--out", type=Path, default=OUT / "rulings-corpus")
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    ids = set(args.id or [])
    if args.retry:
        for row in iter_cards(args.retry):
            if any(c["status"] != "passed" and (not args.family or c["family"] in args.family)
                   and c["family"] not in ("rulings", "complex_rulings") for c in row["checks"]):
                ids.add(row["id"])
    ledger, jobs = plan(args.snapshot, args.cards, args.family,
                        ids if args.retry or args.id else None)
    if args.retry:
        for row in iter_cards(args.retry):
            if row["id"] in ids and ruling_key(row) != ruling_key(ledger[row["id"]]):
                raise ValueError("Different snapshot supplied for retry")
    args.out.mkdir(parents=True, exist_ok=True)
    plan_file = args.out / "plan.jsonl"
    raw = args.out / "observed.jsonl"
    write_rows(plan_file, jobs.values())
    print("Selected", Counter(x["family"] for j in jobs.values() for x in j["cases"]), flush=True)
    code = 0
    if not args.plan_only:
        code = run(plan_file, raw)
    reconcile(ledger, [] if args.plan_only else iter_cards(raw))
    write_rows(args.out / "ledger.jsonl", ledger.values())
    counts = Counter(x["status"] for x in ledger.values())
    print(counts)
    # A focused rerun should reflect its own outcome, not a known failure
    # loaded from a previous pilot in another test target.
    failed = any(c["status"] != "passed" for r in ledger.values() for c in r["checks"]
                 if c["family"] not in ("rulings", "complex_rulings"))
    if not args.plan_only and not jobs:
        raise ValueError("No matching corpus checks")
    return code or int(not args.plan_only and failed)


if __name__ == "__main__":
    raise SystemExit(main())
